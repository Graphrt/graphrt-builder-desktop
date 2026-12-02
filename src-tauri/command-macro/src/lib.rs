//! `#[command]`: a backend command written once for both hosts.
//!
//! - In the desktop app (feature `desktop`) it is `#[tauri::command]`, unchanged.
//! - In Graphrt Studio (feature `studio`) it adds, next to the function, a hidden module of
//!   the same name with `NAME` (the command name) and `rpc` (an
//!   [`RpcHandler`](../graphrt_lib/host/rpc/type.RpcHandler.html)): `rpc` reads the
//!   arguments from the JSON object the browser posts (camelCase keys, as Tauri reads
//!   them), calls the function (a sync one on the blocking pool) and returns its result as
//!   JSON, or the command's error as `{code, message, details}`.
//!
//! Parameter types are recognised by their last path segment, as Tauri does: `State` is
//! the shared state, `Channel` a progress channel (`{"__channel": "<id>"}` in the JSON),
//! anything else an argument. A command taking `AppHandle`, `Window`, `WebviewWindow` or
//! `Webview` only exists in the desktop app, as does one marked `#[command(desktop_only)]`
//! (its body uses the desktop: dialogs, the file manager, the OS): Studio answers it with
//! the error code `desktop_only`.

use proc_macro::TokenStream;
use proc_macro2::TokenStream as TokenStream2;
use quote::{format_ident, quote};
use syn::parse::Parser;
use syn::punctuated::Punctuated;
use syn::{parse_macro_input, FnArg, Ident, ItemFn, Pat, ReturnType, Token, Type};

/// Types that only exist in the desktop app.
const DESKTOP_ONLY_TYPES: [&str; 4] = ["AppHandle", "Window", "WebviewWindow", "Webview"];

#[proc_macro_attribute]
pub fn command(attributes: TokenStream, item: TokenStream) -> TokenStream {
    let function = parse_macro_input!(item as ItemFn);
    let flags = match Punctuated::<Ident, Token![,]>::parse_terminated.parse(attributes) {
        Ok(flags) => flags,
        Err(error) => return error.to_compile_error().into(),
    };
    let mut desktop_only = false;
    for flag in &flags {
        if flag == "desktop_only" {
            desktop_only = true;
        } else {
            return syn::Error::new(flag.span(), "unknown flag: only `desktop_only`").to_compile_error().into();
        }
    }
    match expand(function, desktop_only) {
        Ok(tokens) => tokens.into(),
        Err(error) => error.to_compile_error().into(),
    }
}

/// How one parameter is filled.
enum Parameter {
    State,
    Channel { key: String },
    Argument { name: Ident, ty: Box<Type>, key: String },
}

fn expand(function: ItemFn, mut desktop_only: bool) -> syn::Result<TokenStream2> {
    let name = function.sig.ident.clone();
    let mut parameters = Vec::new();
    for input in &function.sig.inputs {
        let FnArg::Typed(typed) = input else {
            return Err(syn::Error::new_spanned(input, "commands take no `self`"));
        };
        let segment = last_segment(&typed.ty);
        if DESKTOP_ONLY_TYPES.contains(&segment.as_str()) {
            desktop_only = true;
            continue;
        }
        let Pat::Ident(pattern) = typed.pat.as_ref() else {
            return Err(syn::Error::new_spanned(&typed.pat, "command parameters must be plain names"));
        };
        let key = camel_case(&pattern.ident.to_string());
        parameters.push(match segment.as_str() {
            "State" => Parameter::State,
            "Channel" => Parameter::Channel { key },
            _ => Parameter::Argument { name: pattern.ident.clone(), ty: typed.ty.clone(), key },
        });
    }
    let name_text = name.to_string();
    let rpc_body = if desktop_only {
        quote! {
            ::std::boxed::Box::pin(async move {
                let _ = (__context, __arguments);
                ::std::result::Result::Err(crate::host::rpc::RpcError::desktop_only(NAME))
            })
        }
    } else {
        rpc_body(&function, &parameters)
    };
    let gate = if desktop_only {
        quote! { #[cfg(feature = "desktop")] }
    } else {
        quote! {}
    };
    Ok(quote! {
        #gate
        #[cfg_attr(feature = "desktop", ::tauri::command)]
        #function

        #[cfg(all(feature = "studio", not(feature = "desktop")))]
        #[doc(hidden)]
        #[allow(non_snake_case, clippy::all)]
        pub mod #name {
            #[allow(unused_imports)]
            use super::*;

            /// The command name the browser posts to (`/rpc/<NAME>`).
            pub const NAME: &str = #name_text;

            /// Reads the arguments, calls the command, returns its JSON result.
            pub fn rpc(
                __context: crate::host::rpc::RpcContext,
                __arguments: ::serde_json::Value,
            ) -> crate::host::rpc::RpcFuture {
                #rpc_body
            }
        }
    })
}

fn rpc_body(function: &ItemFn, parameters: &[Parameter]) -> TokenStream2 {
    let name = &function.sig.ident;
    let mut reads = Vec::new();
    let mut call_arguments = Vec::new();
    for (index, parameter) in parameters.iter().enumerate() {
        match parameter {
            Parameter::State => {
                call_arguments.push(quote! { crate::host::State::new(__context.state()?) });
            }
            Parameter::Channel { key } => {
                let variable = format_ident!("__channel_{index}");
                reads.push(quote! { let #variable = __context.channel(&mut __arguments, #key)?; });
                call_arguments.push(quote! { #variable });
            }
            Parameter::Argument { name, ty, key } => {
                let variable = format_ident!("__argument_{}", name);
                reads.push(quote! { let #variable: #ty = __arguments.take(#key)?; });
                call_arguments.push(quote! { #variable });
            }
        }
    }
    let respond = respond(&function.sig.output);
    let call = quote! { super::#name(#(#call_arguments),*) };
    let run = if function.sig.asyncness.is_some() {
        quote! {
            let __output = #call.await;
            #respond
        }
    } else {
        quote! {
            crate::host::spawn_blocking(move || {
                let __output = #call;
                #respond
            })
            .await
            .map_err(crate::host::rpc::RpcError::from_join)?
        }
    };
    quote! {
        ::std::boxed::Box::pin(async move {
            let mut __arguments = crate::host::rpc::Arguments::new(NAME, __arguments)?;
            #(#reads)*
            #run
        })
    }
}

/// Turns `__output` into `Result<Value, RpcError>` by the declared return type.
fn respond(output: &ReturnType) -> TokenStream2 {
    match output {
        ReturnType::Default => quote! {
            let () = __output;
            ::std::result::Result::Ok(::serde_json::Value::Null)
        },
        ReturnType::Type(_, ty) => {
            let segment = last_segment(ty);
            if segment == "AppResult" || segment == "Result" {
                quote! {
                    match __output {
                        ::std::result::Result::Ok(__value) => crate::host::rpc::to_json(&__value),
                        ::std::result::Result::Err(__error) => ::std::result::Result::Err(crate::host::rpc::RpcError::from_command(&__error)),
                    }
                }
            } else {
                quote! { crate::host::rpc::to_json(&__output) }
            }
        }
    }
}

/// The last path segment of a type (`State` for `tauri::State<'_, AppState>`), or "".
fn last_segment(ty: &Type) -> String {
    match ty {
        Type::Path(path) => path.path.segments.last().map(|segment| segment.ident.to_string()).unwrap_or_default(),
        Type::Reference(reference) => last_segment(&reference.elem),
        Type::Paren(inner) => last_segment(&inner.elem),
        Type::Group(inner) => last_segment(&inner.elem),
        _ => String::new(),
    }
}

/// `agent_id` → `agentId`, the key Tauri reads a parameter from.
fn camel_case(snake: &str) -> String {
    let mut camel = String::with_capacity(snake.len());
    let mut upper_next = false;
    for character in snake.trim_start_matches('_').chars() {
        if character == '_' {
            upper_next = true;
        } else if upper_next {
            camel.extend(character.to_uppercase());
            upper_next = false;
        } else {
            camel.push(character);
        }
    }
    camel
}

#[cfg(test)]
mod tests {
    use super::camel_case;

    #[test]
    fn keys_are_camel_case_like_tauri() {
        assert_eq!(camel_case("agent_id"), "agentId");
        assert_eq!(camel_case("remove_keychain_items"), "removeKeychainItems");
        assert_eq!(camel_case("name"), "name");
        assert_eq!(camel_case("on_progress"), "onProgress");
    }
}

# Files and pictures in the builder chat

The chat of the builder (screen 04, "Build with chat") takes files and pictures next to a change
request. Three ways to add them, all ending in the same list of chips above the message box:

- the paperclip next to Send (the system file dialog; the page's file input in the browser preview and Graphrt Studio);
- dropping files anywhere on the chat column (a dashed area shows while you drag; desktop drops come
  through the window drop router with real paths, Linux included, browser and Studio drops through HTML drag and drop);
- pasting a screenshot (a clipboard that holds a picture and no text; pasted text is never touched).

Code: `src/pages/agent-builder/builderAttachments.ts` (the list), `BuilderAttachmentViews.tsx` (chips),
`FileDropTarget` (the dropzone, shared with New agent), backend `src-tauri/src/agent_builder/chat_files.rs`.

## What is taken

| Kind | Types | What happens |
| --- | --- | --- |
| Picture | PNG, JPEG, GIF, WebP | Cleaned of metadata (EXIF, GPS) like a chatbot attachment, sent to the model as image input |
| Document | PDF, Word (.docx), Markdown, text, Excel (.xlsx), CSV, TSV, PowerPoint | Read by the app; see below |

Excel `.xls` / `.xlsm` and Parquet are example input of a new agent only, so the chat refuses them with the reason.
Limits: 8 files per message (4 pictures), 25 MB each, at most 3 background documents and 10 knowledge documents.
Every refusal says which file and why (`ChatFileProblem`); nothing is dropped quietly.

## Pictures and the builder's model

A picture is sent only to a model that looks at pictures (`chat_files::model_sees_pictures`: Claude, Gemini, GPT-4o /
4.1 / 5 / 6, the o-series only on Azure OpenAI, since OpenAI shut those down, and DeepSeek's deepseek-flash (not
deepseek-v4-pro); local and command-line providers do not). For any other model the file is refused when it is
added, naming the model, and again when the request is sent. Add a model to that list when a provider ships one
that sees pictures.

## What a document is for (decided by the builder, never asked)

`file_roles::suggest` (the rules of the New agent page) reads the agent's description, the request and the file's name:

- the job or the name says the agent looks things up in it (price list, FAQ, policy) → **knowledge**: the file goes
  into a knowledge base of its own and the builder wires a `knowledge-retrieval` step to it, like on New agent. A
  request that does not end up using the base removes it again.
- anything else (including an unclear case and spreadsheets) → **background for this conversation only**: a
  shortened text (3,000 characters per file) with emails, phone numbers and ID numbers hidden goes to the model with the
  request. Nothing is kept and the agent never sees it.

The builder's reply ends with one sentence saying which use each document got, in the language of the request.
The names of the files (not the files, not the pictures) are saved with the request (`builder_messages.attachments_json`),
so the chat shows them again when the agent is opened later.

## Model calls

Attaching calls no model. Only sending the request does, one builder call like any change; pictures are sent again
in each repair round of that same request.

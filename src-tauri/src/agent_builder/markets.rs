//! The rates of a report of several markets, kept in a file of the project folder.
//!
//! Money of several countries is converted with a rate the person knows and the app does not. The question about
//! the currencies ([`super::currency::question`]) asks for them; the answer is the file `config/markets.csv`
//! (`country,currency,rate_to_usd`), next to the workflow, where the person edits it without touching a query. The
//! report reads it as a table of its `duckdb.query` step (`tables: { markets: { path: config/markets.csv } }`); the
//! plugin refuses `read_csv` in the SQL itself.
//!
//! - [`reads_file`]: whether a document reads the file, so the project folder must have it;
//! - [`from_reply`]: the file out of a reply that holds it as a fenced `csv` block, checked row by row;
//! - [`skeleton`]: the file with a row for each market and no rate yet, for a folder made before the person answers.

/// Where the file is in the project folder.
pub const PATH: &str = "config/markets.csv";
/// The first line of the file.
pub const HEADER: &str = "country,currency,rate_to_usd";

/// Whether a query or a value of the document reads the file.
pub(crate) fn reads_file(flow_yaml: &str) -> bool {
    flow_yaml.contains(PATH)
}

/// Whether the text is a currency code (three capital letters).
fn is_currency(text: &str) -> bool {
    text.len() == 3 && text.chars().all(|c| c.is_ascii_uppercase())
}

/// The file out of the first fenced `csv` block of `reply` whose first line is the header, normalised (trimmed, one
/// row per line), or `None` when there is none or a row is not `country,currency,rate`: a name, a currency code and a
/// rate above zero. The rate may be empty (not given yet).
pub(crate) fn from_reply(reply: &str) -> Option<String> {
    let mut lines = reply.lines();
    while let Some(line) = lines.next() {
        if !line.trim_start().starts_with("```csv") {
            continue;
        }
        let body: Vec<&str> = lines.by_ref().take_while(|line| !line.trim_start().starts_with("```")).collect();
        let mut rows = body.iter().map(|line| line.trim()).filter(|line| !line.is_empty());
        let first = rows.next()?;
        let header: Vec<String> = first.split(',').map(|cell| cell.trim().to_lowercase()).collect();
        if header.len() != 3 || header[0] != "country" || header[1] != "currency" || !header[2].starts_with("rate") {
            continue;
        }
        let mut file = vec![HEADER.to_owned()];
        for row in rows {
            let cells: Vec<&str> = row.split(',').map(str::trim).collect();
            let [country, currency, rate] = cells[..] else { return None };
            let rate_ok = rate.is_empty() || rate.parse::<f64>().is_ok_and(|value| value > 0.0 && value.is_finite());
            if country.is_empty() || !is_currency(currency) || !rate_ok {
                return None;
            }
            file.push(format!("{country},{currency},{rate}"));
        }
        return (file.len() > 1).then(|| file.join("\n") + "\n");
    }
    None
}

/// The file with a row for each market and no currency or rate: the person fills them in. The names are quoted
/// when they hold a comma.
pub(crate) fn skeleton(markets: &[String]) -> String {
    let mut file = vec![HEADER.to_owned()];
    for market in markets {
        let name = market.trim();
        if name.is_empty() {
            continue;
        }
        file.push(if name.contains(',') { format!("\"{name}\",,") } else { format!("{name},,") });
    }
    file.join("\n") + "\n"
}

#[cfg(test)]
mod tests;

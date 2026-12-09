//! A default of an input that names a country by its name where the data writes codes.
//!
//! Round 23, "Add Vietnam to the countries": the model wrote the default of the `countries` input as `ID, Vietnam`
//! while the `Country` column of the file holds `ID`, `PH`, `VN`. The query compared the column with the list and
//! Vietnam matched nothing; the model asked the person for the exact values the example file already shows. The
//! values of the column are known from the attached file, and a country name has a code the column may hold
//! ([`super::filter_change::country_code`]), so the draft goes back with the code to write.

use serde_json::Value as Json;

use super::file_structure::{ExampleFileInfo, ValueColumnKind};

/// The message for the model when a text default of the `start` step lists a country by its name and the market
/// column of an attached file holds that country as a code; `None` when there is none.
pub(super) fn default_name_problem(flow_yaml: &str, files: &[ExampleFileInfo]) -> Option<String> {
    let document = serde_saphyr::from_str::<Json>(flow_yaml).ok()?;
    let nodes = document.get("graph")?.get("nodes")?.as_array()?;
    let start = nodes.iter().find(|node| node.get("type").and_then(Json::as_str) == Some("start"))?;
    let markets: Vec<(&str, &Vec<String>)> = files
        .iter()
        .flat_map(|file| file.value_columns.iter())
        .filter(|column| column.kind == ValueColumnKind::Market)
        .map(|column| (column.column.as_str(), &column.values))
        .collect();
    let mut found = Vec::new();
    for variable in start.get("variables").and_then(Json::as_array)? {
        let Some(default) = variable.get("default").and_then(Json::as_str) else { continue };
        let name = variable.get("variable").and_then(Json::as_str).unwrap_or("?");
        for token in default.split(',').map(str::trim).filter(|token| !token.is_empty()) {
            let Some(code) = super::filter_change::country_code(token) else { continue };
            for (column, values) in &markets {
                let holds = |wanted: &str| values.iter().any(|value| value.eq_ignore_ascii_case(wanted));
                if !holds(token) && holds(code) {
                    found.push(format!(
                        "the default of `{name}` names `{token}`: the `{column}` column writes it `{code}`"
                    ));
                }
            }
        }
    }
    (!found.is_empty())
        .then(|| format!("{}. Write the values as the column holds them, so the query finds them", found.join("; ")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_builder::file_structure::ValueColumn;

    fn files() -> Vec<ExampleFileInfo> {
        vec![ExampleFileInfo {
            name: "raw.csv".into(),
            value_columns: vec![ValueColumn {
                column: "Country".into(),
                kind: ValueColumnKind::Market,
                values: ["ID", "PH", "VN"].iter().map(|value| (*value).to_owned()).collect(),
            }],
            ..ExampleFileInfo::default()
        }]
    }

    fn flow(default: &str) -> String {
        format!(
            "graph:\n  nodes:\n    - id: start\n      type: start\n      variables:\n        - {{ variable: countries, type: text-input, default: \"{default}\" }}\n"
        )
    }

    #[test]
    fn a_country_name_where_the_column_holds_codes_goes_back_with_the_code() {
        let problem = default_name_problem(&flow("ID, Vietnam"), &files()).unwrap();
        assert!(
            problem.contains("`countries`") && problem.contains("`Vietnam`") && problem.contains("`VN`"),
            "{problem}"
        );
    }

    #[test]
    fn codes_other_columns_and_unknown_names_are_fine() {
        assert_eq!(default_name_problem(&flow("ID, VN"), &files()), None);
        assert_eq!(default_name_problem(&flow("Aurora Run"), &files()), None);
        assert_eq!(default_name_problem(&flow("ID, Vietnam"), &[]), None, "no market column to compare with");
        // A column that holds the names themselves is not a mismatch.
        let mut named = files();
        named[0].value_columns[0].values = vec!["Indonesia".into(), "Vietnam".into()];
        assert_eq!(default_name_problem(&flow("Indonesia, Vietnam"), &named), None);
    }
}

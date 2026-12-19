//! Values derived from freeform tags: the content rating (`iTunEXTC`), cast and crew
//! (`iTunMOVI`) and music credits (`involvedpeople`, `performer`).

use quickav_core::{Credit, Job, Metadata, Person};

use crate::plist;

/// Fills [`Metadata::rating`], [`Metadata::people`] and [`Metadata::credits`] from the
/// freeform tags already read. Tag names are matched without regard to case.
pub(crate) fn derive(metadata: &mut Metadata) {
    let value = |name: &str| {
        metadata
            .freeform
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    };
    let rating = value("iTunEXTC").and_then(rating);
    let people = value("iTunMOVI").map(people).unwrap_or_default();
    let mut found = value("involvedpeople").map(credits).unwrap_or_default();
    found.extend(value("performer").map(credits).unwrap_or_default());
    metadata.rating = rating;
    metadata.people = people;
    metadata.credits = found;
}

/// The rating of an `iTunEXTC` value (`mpaa|PG-13|300|`): its second field.
fn rating(value: &str) -> Option<String> {
    let mut fields = value.split('|');
    let _system = fields.next()?;
    let rating = fields.next()?.trim();
    (!rating.is_empty()).then(|| rating.to_owned())
}

/// Cast and crew from an `iTunMOVI` property list, cast first, then each list of crew.
fn people(value: &str) -> Vec<Person> {
    let Some(list) = plist::parse(value) else {
        return Vec::new();
    };
    let jobs = [
        ("cast", Job::Cast),
        ("directors", Job::Director),
        ("codirectors", Job::Codirector),
        ("producers", Job::Producer),
        ("screenwriters", Job::Screenwriter),
    ];
    let mut out = Vec::new();
    for (key, job) in jobs {
        for entry in list.get(key).map(plist::Value::items).unwrap_or_default() {
            let Some(name) = entry.get("name").and_then(plist::Value::text) else {
                continue;
            };
            let character = (job == Job::Cast)
                .then(|| entry.get("character").or_else(|| entry.get("role")))
                .flatten()
                .and_then(plist::Value::text)
                .map(str::to_owned);
            out.push(Person {
                job,
                name: name.to_owned(),
                character,
            });
        }
    }
    out
}

/// Credits from a list such as `Producer:Jane Doe;Engineer:John Roe` or
/// `Anne (violin)` lines: entries split at `;` and line breaks; `role:name`, or
/// `name (role)`, or just a name.
fn credits(value: &str) -> Vec<Credit> {
    value
        .split([';', '\n'])
        .filter_map(|entry| {
            let entry = entry.trim();
            if let Some((role, name)) = entry.split_once(':') {
                let (role, name) = (role.trim(), name.trim());
                return (!role.is_empty() && !name.is_empty()).then(|| Credit {
                    role: Some(role.to_owned()),
                    name: name.to_owned(),
                });
            }
            if let Some((name, role)) = entry
                .strip_suffix(')')
                .and_then(|inner| inner.rsplit_once('('))
            {
                let (role, name) = (role.trim(), name.trim());
                if !role.is_empty() && !name.is_empty() {
                    return Some(Credit {
                        role: Some(role.to_owned()),
                        name: name.to_owned(),
                    });
                }
            }
            (!entry.is_empty()).then(|| Credit {
                role: None,
                name: entry.to_owned(),
            })
        })
        .collect()
}

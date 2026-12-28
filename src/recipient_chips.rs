//! The chips the composer shows in its To, Cc and Bcc rows. A row's text stays
//! the list of addresses sending reads, and each chip is one of its entries,
//! so the chips always match what gets sent.

use crate::recipient_field::{parse_address, recipient_entries, split_last_entry};
use crate::{RecipientChip, RecipientChips, RecipientDrag, RecipientDragApi, RecipientMove};
use flectar_mail_core::link_safety::shown_email;
use slint::{DataTransfer, ModelRc, VecModel};
use std::rc::Rc;

/// Answers the questions the recipient rows ask `RecipientChips`.
pub(crate) fn install(chips: &RecipientChips<'_>) {
    chips.on_parse(|field| ModelRc::new(VecModel::from(field_chips(&field))));
    chips.on_committed(|field| committed_entries(&field).into());
    chips.on_trailing(|field| entry_being_typed(&field).into());
    chips.on_commit(|committed, typed| commit(&committed, &typed).into());
    chips.on_remove(|committed, index| remove(&committed, index).into());
    chips.on_join(|committed, typed| join(&committed, &typed).into());
    chips.on_relocate(
        |source, target, source_index, target_index, after, same_row| {
            relocate(
                &source,
                &target,
                source_index,
                target_index,
                after,
                same_row,
            )
        },
    );
}

/// Keeps recipient drag payloads inside the application instead of exposing
/// an implementation-specific string to other applications.
pub(crate) fn install_drag_api(api: &RecipientDragApi<'_>) {
    api.on_make_transfer(|field, index| {
        let mut transfer = DataTransfer::default();
        transfer.set_user_data(Rc::new(RecipientDragPayload { field, index }));
        transfer
    });
    api.on_read_transfer(|transfer| {
        match transfer
            .user_data()
            .and_then(|data| data.downcast::<RecipientDragPayload>().ok())
        {
            Some(payload) => RecipientDrag {
                field: payload.field,
                index: payload.index,
                valid: (0..=2).contains(&payload.field) && payload.index >= 0,
            },
            None => RecipientDrag {
                field: -1,
                index: -1,
                valid: false,
            },
        }
    });
}

struct RecipientDragPayload {
    field: i32,
    index: i32,
}

/// One chip per entry, labelled with its name when it has one, and marked
/// when sending can't read it as an address. Addresses show as they do in an
/// open message, while `raw` stays as written for sending and editing.
fn field_chips(field: &str) -> Vec<RecipientChip> {
    recipient_entries(field)
        .map(|entry| match parse_address(entry) {
            Ok(address) => RecipientChip {
                label: shown_label(address.name.as_deref().unwrap_or(&address.email)).into(),
                raw: entry.into(),
                shown: shown_entry(entry, &address.email).into(),
                invalid: false,
            },
            Err(_) => RecipientChip {
                label: entry.into(),
                raw: entry.into(),
                shown: entry.into(),
                invalid: true,
            },
        })
        .collect()
}

/// A name, or an address. A name can be an address as well.
pub(crate) fn shown_label(label: &str) -> String {
    if label.contains('@') {
        shown_email(label)
    } else {
        label.to_owned()
    }
}

/// `entry` with its address, the last thing in it, as an open message shows it.
fn shown_entry(entry: &str, email: &str) -> String {
    match entry.rfind(email) {
        Some(start) => format!(
            "{}{}{}",
            &entry[..start],
            shown_email(email),
            &entry[start + email.len()..]
        ),
        None => entry.to_owned(),
    }
}

/// The entries before the last separator, which typing or pasting one has
/// finished.
fn committed_entries(field: &str) -> String {
    let (finished, _) = split_last_entry(field);
    recipient_entries(finished).collect::<Vec<_>>().join(", ")
}

/// The entry still being typed, after the last separator.
fn entry_being_typed(field: &str) -> &str {
    split_last_entry(field).1.trim_start()
}

/// The committed entries with the typed ones after them, each address once.
fn commit(committed: &str, typed: &str) -> String {
    let mut entries: Vec<&str> = recipient_entries(committed).collect();
    for entry in recipient_entries(typed) {
        if !entries.iter().any(|kept| same_recipient(kept, entry)) {
            entries.push(entry);
        }
    }
    entries.join(", ")
}

/// Whether two entries are one recipient: the same address in any case,
/// whatever names they carry, or the same text when either isn't an address.
fn same_recipient(first: &str, second: &str) -> bool {
    match (parse_address(first), parse_address(second)) {
        (Ok(first), Ok(second)) => first.email.eq_ignore_ascii_case(&second.email),
        _ => first.eq_ignore_ascii_case(second),
    }
}

/// The committed entries without the one at `index`.
fn remove(committed: &str, index: i32) -> String {
    let mut entries: Vec<&str> = recipient_entries(committed).collect();
    if let Ok(index) = usize::try_from(index)
        && index < entries.len()
    {
        entries.remove(index);
    }
    entries.join(", ")
}

/// The committed entries with the one being typed after them, as the row's
/// text while it's typed.
fn join(committed: &str, typed: &str) -> String {
    let mut entries: Vec<&str> = recipient_entries(committed).collect();
    let typed = typed.trim();
    if !typed.is_empty() {
        entries.push(typed);
    }
    entries.join(", ")
}

fn relocate(
    source: &str,
    target: &str,
    source_index: i32,
    target_index: i32,
    after: bool,
    same_row: bool,
) -> RecipientMove {
    let mut source_entries: Vec<String> = recipient_entries(source).map(str::to_owned).collect();
    let Ok(source_index) = usize::try_from(source_index) else {
        return RecipientMove {
            source: source.into(),
            target: target.into(),
        };
    };
    if source_index >= source_entries.len() {
        return RecipientMove {
            source: source.into(),
            target: target.into(),
        };
    }

    if same_row {
        if target_index == source_index as i32 {
            return RecipientMove {
                source: source.into(),
                target: source.into(),
            };
        }
        let mut insertion = insertion_index(target_index, after, source_entries.len());
        if source_index < insertion {
            insertion -= 1;
        }
        let entry = source_entries.remove(source_index);
        source_entries.insert(insertion, entry);
        let moved = source_entries.join(", ");
        return RecipientMove {
            source: moved.clone().into(),
            target: moved.into(),
        };
    }

    let entry = source_entries.remove(source_index);
    let mut target_entries: Vec<String> = recipient_entries(target).map(str::to_owned).collect();
    let insertion = insertion_index(target_index, after, target_entries.len());
    target_entries.insert(insertion, entry);
    RecipientMove {
        source: source_entries.join(", ").into(),
        target: target_entries.join(", ").into(),
    }
}

fn insertion_index(target_index: i32, after: bool, len: usize) -> usize {
    if target_index < 0 {
        return len;
    }
    let index = usize::try_from(target_index).unwrap_or(len);
    (index + usize::from(after)).min(len)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_entry_is_a_chip_named_as_it_is_sent() {
        let chips = field_chips(
            "\"Doe, Jane\" <jane@example.com>, bob@example.com; not-an-email\nada@example.com",
        );
        let shown: Vec<_> = chips
            .iter()
            .map(|chip| (chip.label.as_str(), chip.invalid))
            .collect();
        assert_eq!(
            shown,
            [
                ("Doe, Jane", false),
                ("bob@example.com", false),
                ("not-an-email", true),
                ("ada@example.com", false),
            ]
        );
        assert_eq!(chips[0].raw.as_str(), "\"Doe, Jane\" <jane@example.com>");
    }

    #[test]
    fn an_address_shows_as_in_an_open_message_and_stays_as_written() {
        let field = "Ann <ann@\u{430}\u{440}\u{440}\u{4cf}\u{435}.com>, \
                     ann@\u{430}\u{440}\u{440}\u{4cf}\u{435}.com, \
                     info@b\u{fc}cher.de, \"Doe, Jane\" <jane@example.com>";
        let chips = field_chips(field);
        let shown: Vec<_> = chips
            .iter()
            .map(|chip| (chip.label.as_str(), chip.shown.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                ("Ann", "Ann <ann@xn--80ak6aa92e.com>"),
                ("ann@xn--80ak6aa92e.com", "ann@xn--80ak6aa92e.com"),
                ("info@b\u{fc}cher.de", "info@b\u{fc}cher.de"),
                ("Doe, Jane", "\"Doe, Jane\" <jane@example.com>"),
            ]
        );
        let written: Vec<_> = chips.iter().map(|chip| chip.raw.to_string()).collect();
        assert_eq!(written, recipient_entries(field).collect::<Vec<_>>());
    }

    #[test]
    fn a_separator_finishes_the_entries_before_it() {
        assert_eq!(
            committed_entries("alice@example.com, bo"),
            "alice@example.com"
        );
        assert_eq!(entry_being_typed("alice@example.com, bo"), "bo");
        assert_eq!(committed_entries("alice@example.com"), "");
        assert_eq!(entry_being_typed("alice@example.com"), "alice@example.com");
        // A list pasted one address per line.
        let pasted = "ada@example.com\ngrace@example.com\nalan@example.com";
        assert_eq!(
            committed_entries(pasted),
            "ada@example.com, grace@example.com"
        );
        assert_eq!(entry_being_typed(pasted), "alan@example.com");
        // A comma in a quoted name isn't a separator.
        assert_eq!(committed_entries("\"Doe, Jane"), "");
        assert_eq!(entry_being_typed("\"Doe, Jane"), "\"Doe, Jane");
    }

    #[test]
    fn an_address_is_added_once_whatever_its_name() {
        let committed = commit("Ada <ada@example.com>", "bob@example.com");
        assert_eq!(committed, "Ada <ada@example.com>, bob@example.com");
        assert_eq!(commit(&committed, "ADA@example.com"), committed);
        assert_eq!(
            commit(
                &committed,
                "Bob Builder <bob@example.com>, carol@example.com"
            ),
            "Ada <ada@example.com>, bob@example.com, carol@example.com"
        );
        assert_eq!(commit("not-an-email", "Not-An-Email"), "not-an-email");
    }

    #[test]
    fn removing_and_joining_keep_the_other_entries() {
        assert_eq!(
            remove("ada@example.com, bob@example.com", 0),
            "bob@example.com"
        );
        assert_eq!(remove("ada@example.com", 3), "ada@example.com");
        assert_eq!(remove("ada@example.com", -1), "ada@example.com");
        assert_eq!(join("ada@example.com", " bo "), "ada@example.com, bo");
        assert_eq!(join("", ""), "");
    }

    #[test]
    fn recipients_can_be_reordered_and_moved_between_fields() {
        let moved = relocate(
            "ada@example.com, bob@example.com, carol@example.com",
            "",
            0,
            2,
            true,
            true,
        );
        assert_eq!(
            moved.source,
            "bob@example.com, carol@example.com, ada@example.com"
        );

        let moved = relocate(
            "ada@example.com, bob@example.com, carol@example.com",
            "",
            0,
            1,
            true,
            true,
        );
        assert_eq!(
            moved.source,
            "bob@example.com, ada@example.com, carol@example.com"
        );

        let moved = relocate(
            "\"Doe, Jane\" <jane@example.com>, bob@example.com",
            "carol@example.com",
            0,
            0,
            false,
            false,
        );
        assert_eq!(moved.source, "bob@example.com");
        assert_eq!(
            moved.target,
            "\"Doe, Jane\" <jane@example.com>, carol@example.com"
        );
    }
}

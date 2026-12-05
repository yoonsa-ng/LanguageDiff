//! A champion name misread past what the fuzzy match over every champion allows is still recognised when it is
//! close to one of the champions already seen in this game.
use ld_core::classify::{canon, classify, LineInfo, Roster};

fn champ_of(line: &str, roster: Option<&Roster>) -> Option<String> {
    match classify(&canon(line), roster) {
        LineInfo::Player { champ, .. } => Some(champ),
        _ => None,
    }
}

#[test]
fn misread_champion_matches_one_seen_in_the_game() {
    let line = "21:17 [All] Some Player (Onama): por que hablas asi";
    assert_eq!(champ_of(line, None), None, "too far from every champion on its own");
    let mut r = Roster::new(1);
    r.observe("20:01 Teammate (Ahri): Orianna used Flash");
    assert_eq!(champ_of(line, Some(&r)).as_deref(), Some("Orianna"));
}

#[test]
fn unrelated_name_is_not_forced_onto_the_roster() {
    let mut r = Roster::new(1);
    r.observe("20:01 Teammate (Ahri): Orianna used Flash");
    assert_eq!(champ_of("21:17 [All] Some Player (Qwxyzk): hola", Some(&r)), None);
}

#[test]
fn close_misreads_still_match_without_a_roster() {
    assert_eq!(champ_of("20:47 [Team] alejo (Pancheon): voy", None).as_deref(), Some("Pantheon"));
    assert_eq!(champ_of("26:05 [All] Samu (Velgar): is bot", None).as_deref(), Some("Veigar"));
}

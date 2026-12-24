//! Game names in a translation into another language come out in that language's official words.
use ld_core::gamelex::localise;

#[test]
fn english_names_become_the_target_language_names() {
    assert_eq!(localise("Yasuo가 또 죽었어", "ko"), "야스오가 또 죽었어");
    assert_eq!(localise("Flash 없어", "ko"), "점멸 없어");
    assert_eq!(localise("亚索又送了, 没有Flash", "zh"), "亚索又送了, 没有闪现");
    assert_eq!(localise("Lee Sin 来了", "zh-CN"), "李青 来了");
    assert_eq!(localise("Lee Sin 來了", "zh-TW"), "李星 來了");
    assert_eq!(localise("compra Zhonya's Hourglass", "es"), "compra Reloj de Arena de Zhonya");
}

#[test]
fn english_target_and_other_words_are_left_alone() {
    assert_eq!(localise("Yasuo again", "en"), "Yasuo again");
    assert_eq!(localise("flashy plays", "ko"), "flashy plays");
    assert_eq!(localise("Flashlight", "ko"), "Flashlight");
}

#[test]
fn lower_case_spells_get_the_target_name_before_translating() {
    use ld_core::gamelex::names_in as spells_in;
    assert_eq!(spells_in("no flash", "ko"), "no 점멸");
    assert_eq!(spells_in("FLASH down, ignite up", "ko"), "점멸 down, 점화 up");
    assert_eq!(spells_in("no flash", "en"), "no flash");
    assert_eq!(spells_in("flashy", "ko"), "flashy");
}

#[test]
fn champions_and_game_words_from_a_na_game() {
    use ld_core::gamelex::names_in;
    assert_eq!(names_in("this varus", "ko"), "this 바루스");
    assert_eq!(names_in("daddy will carry", "ko"), "daddy will 캐리");
    assert_eq!(names_in("report jungle", "ko"), "report 정글");
    assert_eq!(ld_core::gamelex::post_fix("정글 신고해", "report jg", "ko"), "정글 리폿해");
    // 신고 is also "wearing", and 무료하다 "to be bored"
    assert_eq!(ld_core::gamelex::post_fix("나는 이미 신발을 신고 있어", "i already have boots on", "ko"), "나는 이미 신발을 신고 있어");
    assert_eq!(ld_core::gamelex::post_fix("신발을 신고 있는데 왜 리폿해", "why report me im wearing boots", "ko"), "신발을 신고 있는데 왜 리폿해");
    assert_eq!(ld_core::gamelex::post_fix("너무 무료해", "so bored", "ko"), "너무 무료해");
    assert_eq!(names_in("why did you feed him", "ko"), "why did you 피딩 him");
    assert_eq!(names_in("Conqueror Darius is good", "ko"), "정복자 다리우스 is good");
    // names that are also English words count as names too: nobody capitalises in chat
    assert_eq!(names_in("heal me", "ko"), "회복 me");
    assert_ne!(names_in("thresh hook", "ko"), "thresh hook");
    assert_eq!(names_in("bardic", "ko"), "bardic");
}

#[test]
fn names_are_marked_for_the_translator() {
    use ld_core::gamelex::{localise, protect, unprotect};
    let k = "<span translate=\"no\" class=\"notranslate\">";
    assert_eq!(protect("their adc has no flash", "ko").unwrap(), format!("their {k}adc</span> has no {k}Flash</span>"));
    assert_eq!(protect("daddy will carry", "ko").unwrap(), format!("daddy will {k}캐리</span>"));
    assert_eq!(protect("a < b & no varus", "ko").unwrap(), format!("a &lt; b &amp; no {k}Varus</span>"));
    assert_eq!(protect("hello there", "ko"), None);
    assert_eq!(protect("no flash", "en"), None);
    // an answer as Google gives it
    let back = unprotect(&format!("상대 원딜은 {k}Flash</span> 없어요"), "ko");
    assert_eq!(localise(&back, "ko"), "상대 원딜은 점멸 없어요");
    assert_eq!(localise(&unprotect(&format!("{k}정복자</span> {k}Garen</span> 은 좋습니다"), "ko"), "ko"), "정복자 가렌은 좋습니다");
}

#[test]
fn nouns_stay_english_for_the_translator_and_are_swapped_after() {
    use ld_core::gamelex::{post_fix, protect, unprotect};
    let k = "<span translate=\"no\" class=\"notranslate\">";
    assert_eq!(protect("worried about that gank", "ko").unwrap(), format!("worried about that {k}gank</span>"));
    assert_eq!(unprotect(&format!("저요? 전 그 {k}gank</span> 때문에 걱정했어요."), "ko"), "저요? 전 그 갱 때문에 걱정했어요.");
    assert_eq!(unprotect(&format!("{k}support</span> 차이"), "ko"), "서폿 차이");
    assert_eq!(unprotect(&format!("{k}jg</span> 가 받았어요"), "ko"), "정글이 받았어요");
    assert_eq!(unprotect(&format!("{k}jungler</span>을 봐"), "ko"), "정글러를 봐");
    assert_eq!(protect("let me drag this out", "ko"), None);
    assert_eq!(post_fix("무료 드래곤?", "free drag?", "ko"), "공짜 드래곤?");
    assert_eq!(post_fix("무료 드래곤?", "free drag?", "es"), "무료 드래곤?");
}

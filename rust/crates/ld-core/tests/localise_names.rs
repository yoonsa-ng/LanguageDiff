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
    assert_eq!(names_in("why did you feed him", "ko"), "why did you 피딩 him");
    assert_eq!(names_in("Conqueror Darius is good", "ko"), "정복자 다리우스 is good");
    // everyday words stay unless written as the name
    assert_eq!(names_in("heal me", "ko"), "heal me");
    assert_eq!(names_in("the bard was great", "ko"), "the bard was great");
    assert_ne!(names_in("Thresh hook", "ko"), "Thresh hook");
    assert_eq!(names_in("thresh", "ko"), "thresh");
}

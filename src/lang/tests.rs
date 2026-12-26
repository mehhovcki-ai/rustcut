use super::*;

/// what a translation makes of the values that `format!` was given for this pattern
macro_rules! put {
    ($translation:expr, $pattern:literal $($rest:tt)*) => {
        put_together(&ALL[1], &About::default(), $translation, $pattern, format_args!($pattern $($rest)*))
    };
}

#[test]
fn words_are_bent_by_what_they_say_about_themselves() {
    let entries = ["громкость{=ж|чего:громкости}", "размер{=м|чего:размера}", "маски{=мн}", "{n} клипов"].map(apart);
    assert_eq!(entries.map(|e| e.0), ["громкость", "размер", "маски", "{n} клипов"]);
    // one that has nothing to say here, which is not the same as a missing one
    assert_eq!(apart("{=}").0, "");
    let about: About = entries.into_iter().filter_map(|(w, a)| Some((w, a?))).collect();
    let say = |translation: &str, what: &str| put_together(&ALL[1], &about, translation, "Changed {what}", format_args!("Changed {what}"));
    let kind = "{what|ж:Изменена|м:Изменён|мн:Изменены|Изменено:} {what}";
    assert_eq!(
        ["громкость", "размер", "маски", "Мой клип: 2"].map(|w| say(kind, w)),
        ["Изменена громкость", "Изменён размер", "Изменены маски", "Изменено: Мой клип: 2"]
    );
    // who does not say how it is bent stays as it is, and so does what somebody typed
    assert_eq!(
        ["громкость", "размер", "маски", "видео.mp4"].map(|w| say("Правка {what:чего}", w)),
        ["Правка громкости", "Правка размера", "Правка маски", "Правка видео.mp4"]
    );
}

#[test]
fn plural_forms() {
    let clips = |n: i64| put!("{n} {n|клип|клипа|клипов}", "{n} clips");
    let want = ["0 клипов", "1 клип", "2 клипа", "4 клипа", "5 клипов", "11 клипов", "12 клипов", "21 клип", "22 клипа", "111 клипов"];
    assert_eq!([0, 1, 2, 4, 5, 11, 12, 21, 22, 111].map(clips), want);
    assert_eq!([0, 1, 2].map(two), [1, 0, 1]);
    // the numbers of two things at a time, and one that is no whole number
    let (bad, all) = (1, 5);
    assert_eq!(put!("из {all} {all|файла|файлов|файлов} {bad} {bad|плохой|плохих|плохих}", "{bad} of {all}"), "из 5 файлов 1 плохой");
    let x = 1.5;
    assert_eq!(put!("{1} {1|доля|доли|долей}", "{:.1} parts", x), "1,5 доли");
}

#[test]
fn names_keep_their_order_free() {
    let (a, b, n, name) = ("a", "b", 3, "10.5 and {n}.mp4".to_string());
    assert_eq!(put!("{name}: ещё {n}", "{n} more in {name}"), "10.5 and {n}.mp4: ещё 3", "what somebody typed stays as it is");
    assert_eq!(put!("{2} из {1}", "{} of {}", a, b), "b из a");
    assert_eq!(put!("{} из {}", "{} of {}", a, b), "a из b");
    // rounded, with a sign, padded: the point is another one only in numbers
    let x = 0.25f32;
    assert_eq!(put!("{x} дБ: {}", "{x:+.2} dB in {}", name), "+0,25 дБ: 10.5 and {n}.mp4");
    assert_eq!(put!("№ {n}: {}", "{n:03} is {}", a), "№ 003: a");
    assert_eq!(put!("{x:.1} dB at {}", "{x:.1} dB at {}", name), "0,2 dB at 10.5 and {n}.mp4", "without a translation");
    // brackets that are meant to be there, an empty value at the end
    let none = "";
    assert_eq!(put!("К {{}}: {}", "Added {} to {{}}", a), "К {}: a");
    assert_eq!(put!("Готово: {}", "Done {}", none), "Готово: ");
    // a value that is written in several parts, and two that nobody can tell apart
    let list = vec![1, 2];
    assert_eq!(put!("{list} из {n}", "{list:?} of {n}"), "[1, 2] из 3");
    assert_eq!(put!("{n} {a}", "{a}{n}"), "a3");
    // what is known beforehand is one text with the words around it
    assert_eq!(put!("Версия {1}, {2}, {3}", "Version {} of {}, {}", "0.1.3", a, env!("CARGO_PKG_NAME")), "Версия 0.1.3, a, rustcut");
    // a translation that asks for something that is not there breaks nothing
    assert_eq!(put!("{m} клипов", "{n} clips"), "3 clips");
    // texts of any length are written in one go
    assert_eq!(
        put!(
            "{1}!{2}",
            "{} is a sentence that is long enough to be more than what fits into a hundred and twenty-eight letters, because the compiler has another way to keep those {}",
            a,
            b
        ),
        "a!b"
    );
}

#[test]
fn the_language_of_the_system() {
    let env = |all: &'static [(&str, &str)]| {
        let list = from_env(move |n| all.iter().find(|a| a.0 == n).map(|a| a.1.to_string()));
        ALL[best(list).unwrap_or(0)].code
    };
    assert_eq!(env(&[("LANG", "ru_RU.UTF-8")]), "ru");
    assert_eq!(env(&[("LANG", "ru_RU.UTF-8"), ("LC_ALL", ""), ("LC_MESSAGES", "en_US.UTF-8")]), "en");
    assert_eq!(env(&[("LANG", "de_DE.UTF-8"), ("LANGUAGE", "de:ru:en")]), "ru", "the first one we have");
    assert_eq!(env(&[("LANG", "C"), ("LANGUAGE", "ru")]), "en");
    assert_eq!(env(&[("LANG", "de_DE@euro")]), "en");
    assert_eq!(env(&[]), "en");
    // Windows and the Mac
    assert_eq!(["ru-RU", "ru", "RU_ru.KOI8-R"].map(find), [Some(1); 3]);
    assert_eq!(best(vec!["fr-FR".into(), "en-GB".into(), "ru-RU".into()]), Some(0));
    system(); // whatever it says, it does not crash

    speak("ru");
    assert_eq!(now().code, "ru");
    speak("tlh");
    assert_eq!(now().code, "en", "one that a newer version has");
}

#[test]
fn a_file_for_translators() {
    let file = "# head\nmsgid \"\"\nmsgstr \"\"\n\"Language: ru\\n\"\n\n#. on a button\n#: ui/a.rs\nmsgid \"Say \\\"no\\\"\"\nmsgstr \"\"\n\"Скажи \"\n\"«нет»\\n\"\n\nmsgctxt \"page\"\nmsgid \"Cut\"\nmsgstr \"Монтаж\"\nmsgid \"Later\"\nmsgstr \"\"\n";
    let all = read(file);
    let want = [("Say \"no\"", "Скажи «нет»\n"), ("page\u{4}Cut", "Монтаж"), ("Later", "")];
    assert_eq!(all, want.map(|(a, b)| (a.to_string(), b.to_string())));
}

/// every language can be read, and is written in letters the window has
#[test]
fn files_are_whole() {
    for l in &ALL {
        let all = read(l.file.unwrap_or(""));
        assert!(l.file.is_none() || all.len() > 1000, "{}", l.code);
        let mut keys = std::collections::HashSet::new();
        for (key, text) in &all {
            assert!(keys.insert(key), "{}: {key} is there twice", l.code);
            let (text, about) = apart(text);
            let values = |text: &str| parts(text).iter().any(|p| matches!(p, Part::Value(..)));
            assert!(text.is_empty() || about == Some("") || values(key) == values(text), "{}: {key} and {text}", l.code);
        }
    }
}

#[test]
fn found_in_both_languages() {
    assert!(fits("bLu gauss", &["Gaussian blur", "soft"]) && !fits("sharp", &["Gaussian blur"]));
    speak("ru");
    assert_eq!(low("Ещё"), "еще");
    let word = text("Transitions").to_string();
    assert_ne!(word, "Transitions");
    assert!(fits(&word, &["Transitions"]) && fits("transi", &["Transitions"]));
    assert_eq!(given("Video 2"), "Видео 2");
    assert_eq!((given("Video by me"), given("holiday 2")), ("Video by me".into(), "holiday 2".into()));
}

#[test]
fn what_another_thread_says_is_known() {
    speak("ru");
    let (n, e) = (3, "no such file");
    let there = std::thread::spawn(move || (tf!("The microphone could not be opened: {e}"), tf!("{n} clips"))).join().unwrap();
    assert_eq!(there, ("The microphone could not be opened: no such file".into(), "3 clips".into()), "it speaks English");
    // alone and in the middle of a sentence of ours
    assert_eq!(without_others(&there.0), "");
    assert_eq!(without_others(&format!("Беда: {}", there.0)), "Беда: ");
    assert_eq!(without_others(&there.1), "");
    // nobody has said this one with t!( )
    assert_eq!(without_others("A sentence that nobody has wrapped"), "A sentence that nobody has wrapped");
}

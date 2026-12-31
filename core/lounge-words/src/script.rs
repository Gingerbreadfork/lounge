//! Rules for writing that puts no spaces between its words, as Chinese and Japanese do.

/// Whether `c` is a Chinese character, which may be a word by itself.
pub fn is_han(c: char) -> bool {
    matches!(u32::from(c), 0x3005..=0x3007 | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x3FFFF)
}

/// Whether `c` is a Chinese character or Japanese kana, which text may be cut between. Thai and its
/// neighbours have no spaces either, but a cut there can split a syllable.
pub fn spaceless(c: char) -> bool {
    is_han(c) || matches!(u32::from(c), 0x3040..=0x30FF | 0x31F0..=0x31FF | 0xFF66..=0xFF9F)
}

/// Whether more of `text` is in Chinese characters and kana than in plain Latin letters.
pub fn mostly_spaceless(text: &str) -> bool {
    text.chars().filter(|&c| spaceless(c)).count() > text.chars().filter(char::is_ascii_alphabetic).count()
}

/// `text`, cut short, without the marks it should not end with before an ellipsis: those in `also`,
/// a full-width comma or colon, and one that opens a quote or a bracket. German closes a quote with
/// “, so that one goes only from text with Chinese characters or kana.
pub fn trim_cut<'a>(text: &'a str, also: &[char]) -> &'a str {
    let opens = text.contains(spaceless);
    text.trim_end_matches(|c| also.contains(&c) || matches!(c, '，' | '、' | '；' | '：' | '（' | '《' | '〈' | '「' | '『' | '【' | '〔') || opens && matches!(c, '“' | '‘'))
}

/// Whether `next`, a character beside a word, carries the word on past its letter `edge`. A word
/// may end on either side of a Chinese character.
pub fn carries_on(next: char, edge: char) -> bool {
    next.is_alphanumeric() && !is_han(next) && !is_han(edge)
}

/// How much comes before a ！ or ？ that ends a sentence. After less it is taken for part of a
/// title, as in "ラブライブ！" and "你好！李焕英".
const SHORTEST_ASKED: usize = 12;

/// The first sentence of `text`, or all of it when it has one. A Latin full stop ends one when a
/// space follows. A full-width mark needs no space, but ends none inside a quote or a bracket, nor
/// before a kana particle that begins no sentence, which follows a name such as "モーニング娘。".
pub fn first_sentence(text: &str) -> &str {
    let stop = text.find(". ").map(|at| at + 1);
    &text[..stop.into_iter().chain(full_width_end(text)).min().unwrap_or(text.len())]
}

fn full_width_end(text: &str) -> Option<usize> {
    let (mut open, mut quoted) = (0usize, false);
    for (before, (at, c)) in text.char_indices().enumerate() {
        match c {
            '"' => quoted = !quoted,
            '“' | '‘' | '「' | '『' | '《' | '（' | '(' => open += 1,
            '”' | '’' | '」' | '』' | '》' | '）' | ')' => open = open.saturating_sub(1),
            '。' | '！' | '？' if open == 0 && !quoted && (c == '。' || before >= SHORTEST_ASKED) => {
                let rest = &text[at..];
                let end = rest.find(|c| !matches!(c, '。' | '！' | '？')).unwrap_or(rest.len());
                if !rest[end..].starts_with(['の', 'は', 'が', 'を', 'に']) {
                    return Some(at + end);
                }
            }
            _ => {}
        }
    }
    None
}

/// Where the last whole word of a cut `text` ends, which is its last space. None without a space,
/// or where what follows it is written without any and may be cut anywhere.
pub fn last_word_end(text: &str) -> Option<usize> {
    text.rfind(char::is_whitespace).filter(|at| !text[*at..].contains(spaceless))
}

/// `text` with full-width letters, digits, signs and spaces, as a Chinese keyboard may type them,
/// in their usual width.
pub fn usual_width(text: &str) -> String {
    let usual = |c: char| match c {
        '\u{FF01}'..='\u{FF5E}' => char::from_u32(u32::from(c) - 0xFEE0).unwrap_or(c),
        '\u{3000}' => ' ',
        c => c,
    };
    text.chars().map(usual).collect()
}

/// Whether `c` sets the items of a typed list apart as a comma does. A Chinese keyboard types ， and 、.
pub fn is_comma(c: char) -> bool {
    matches!(c, ',' | '，' | '、')
}

/// Whether `c` is a semicolon, in either width.
pub fn is_semicolon(c: char) -> bool {
    matches!(c, ';' | '；')
}

/// What stands between the parts of a line in the language in use, as in "2008, Drama".
pub fn comma() -> &'static str {
    if in_chinese() { "，" } else { ", " }
}

/// What stands between names listed one after another in the language in use.
pub fn name_comma() -> &'static str {
    if in_chinese() { "、" } else { ", " }
}

/// Whether the language in use is Chinese, in either kind of characters.
pub fn in_chinese() -> bool {
    crate::language().split('-').next() == Some("zh")
}

/// `text` without a space between two Chinese characters, as a day and a time of day joined by one
/// leave: "明天 上午 9:30" is "明天上午 9:30".
pub fn close_up(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut letters = text.chars().peekable();
    while let Some(c) = letters.next() {
        if c != ' ' || !out.ends_with(is_han) || !letters.peek().copied().is_some_and(is_han) {
            out.push(c);
        }
    }
    out
}

/// Sentences one after another, with a space between two unless the first ends in a full-width mark.
pub fn sentences<S: AsRef<str>>(said: &[S]) -> String {
    let mut all = String::new();
    for sentence in said.iter().map(S::as_ref) {
        if !all.is_empty() && !all.ends_with(['。', '！', '？']) {
            all.push(' ');
        }
        all.push_str(sentence);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_writing_without_spaces_is_spaceless() {
        assert!("流浪地球々のスーパー𠮷".chars().all(spaceless));
        assert!(!"Über Ёлка 한국어 العربية ห้องน้ำ ຫ້ອງ ខ្មែរ မြန်မာ 123，。".chars().any(spaceless));
        assert!("流々𠮷".chars().all(is_han) && !"のスท국a".chars().any(is_han));
    }

    #[test]
    fn a_word_ends_beside_writing_without_spaces() {
        assert!(carries_on('i', 'n') && carries_on('я', 'а') && carries_on('국', '한'));
        assert!(!carries_on(' ', 'n') && !carries_on('灯', '主') && !carries_on('视', 'V') && !carries_on('V', '视'));
        assert!(carries_on('น', 'ง') && carries_on('ト', 'ブ') && carries_on('ラ', 'D') && !carries_on('ラ', '室'));
    }

    #[test]
    fn a_first_sentence_ends_as_its_writing_ends_one() {
        assert_eq!(first_sentence("Tonight. And more."), "Tonight.");
        assert_eq!(first_sentence("Version 2.5 of it"), "Version 2.5 of it");
        assert_eq!(first_sentence("Сегодня. И ещё."), "Сегодня.");
        assert_eq!(first_sentence("太阳即将毁灭。人类开启计划。"), "太阳即将毁灭。");
        assert_eq!(first_sentence("他能否找到失散多年的女儿？！没人知道。"), "他能否找到失散多年的女儿？！");
        // A mark in a title or a quote ends no sentence.
        assert_eq!(first_sentence("ラブライブ！サンシャイン!!の続編。舞台は沼津。"), "ラブライブ！サンシャイン!!の続編。");
        assert_eq!(first_sentence("Based on \"けいおん！\" the show follows a band. Then it ends."), "Based on \"けいおん！\" the show follows a band.");
        assert_eq!(first_sentence("「え？」と彼は言った。"), "「え？」と彼は言った。");
        assert_eq!(first_sentence("你好！李焕英"), "你好！李焕英");
        assert_eq!(first_sentence("この素晴らしい世界に祝福を！の第2期。冒険は続く。"), "この素晴らしい世界に祝福を！の第2期。");
        assert_eq!(first_sentence("モーニング娘。のメンバーが旅に出る。温泉へ。"), "モーニング娘。のメンバーが旅に出る。");
        assert_eq!(first_sentence("主人公は高校生。ところが事件が起きる。"), "主人公は高校生。");
        assert_eq!(first_sentence("他说：“快走。”然后离开。再没回来。"), "他说：“快走。”然后离开。");
        assert_eq!(first_sentence("该剧改编自热门小说《你好！旧时光》并大获成功。"), "该剧改编自热门小说《你好！旧时光》并大获成功。");
        assert_eq!(first_sentence("他說：「快走。」然後離開。再沒回來。"), "他說：「快走。」然後離開。");
        assert_eq!(first_sentence("没有句号"), "没有句号");
    }

    #[test]
    fn a_cut_falls_back_to_a_space_only_for_words_with_spaces() {
        assert_eq!(last_word_end("Two wor"), Some(3));
        assert_eq!(last_word_end("Ещё сло"), Some("Ещё".len()));
        assert_eq!(last_word_end("Oneword"), None);
        assert_eq!(last_word_end("ห้อง น้ำใ"), Some("ห้อง".len()));
        assert_eq!(last_word_end("BBC 地球脉动第二季"), None);
        assert_eq!(last_word_end("地球脉动 Planet Ear"), Some("地球脉动 Planet".len()));
    }

    #[test]
    fn parts_and_sentences_are_joined_as_the_language_joins_them() {
        const SHIPPED: crate::Catalogs = &[("ru", ""), ("zh-CN", ""), ("zh-TW", "")];
        let joins = |tag: &str| crate::in_language(tag, &[SHIPPED], || (comma(), name_comma()));
        assert_eq!((joins("en"), joins("ru")), ((", ", ", "), (", ", ", ")));
        assert_eq!((joins("zh-CN"), joins("zh-TW"), joins("zh-HK")), (("，", "、"), ("，", "、"), ("，", "、")));
        assert_eq!(sentences(&["It stopped.", "Try again."]), "It stopped. Try again.");
        assert_eq!(sentences(&["已停止。", "请重试。"]), "已停止。请重试。");
        assert_eq!(sentences(&["One."]), "One.");
    }

    #[test]
    fn a_cut_ends_with_no_mark_that_leads_on() {
        for opening in ["（", "《", "〈", "「", "『", "【", "〔", "“", "‘", "，", "："] {
            assert_eq!(trim_cut(&format!("庆余年 第二季{opening}"), &[]), "庆余年 第二季");
        }
        assert_eq!(trim_cut("das Lied „Heimat“", &[]), "das Lied „Heimat“");
        assert_eq!(trim_cut("one, two, ", &[',', ' ']), "one, two");
    }

    #[test]
    fn a_day_and_a_time_in_chinese_stand_together() {
        assert_eq!(close_up("明天 上午 9:30"), "明天上午 9:30");
        assert_eq!(close_up("星期五 09:30"), "星期五 09:30");
        assert_eq!(close_up("Tomorrow, 9:30 am"), "Tomorrow, 9:30 am");
        assert_eq!(close_up("завтра 9:30"), "завтра 9:30");
    }

    #[test]
    fn full_width_letters_take_their_usual_width() {
        assert_eq!(usual_width("ＣＣＴＶ－１３　新闻"), "CCTV-13 新闻");
        assert_eq!(usual_width("Ёлка café 新闻"), "Ёлка café 新闻");
    }
}

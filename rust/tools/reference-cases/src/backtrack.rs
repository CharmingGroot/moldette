use moldette_core::{RegexLimits, Spans};

use crate::json;
use crate::regex::kind_name;
use crate::spec::Numbers;

const STEPS: u64 = 20_000;
const GENERATED: usize = 1500;

const PATTERNS: &[&str] = &[
    "foo(?=bar)",
    "foo(?!bar)",
    "(?<=bar)foo",
    "(?<!bar)foo",
    "(?<=a|bc|)c",
    "(?<=a+(b*))c",
    r"(?<=^|\W)\w+(?=\W|$)",
    r"(?<=\p{Greek}{2})\w",
    r"(\w+) \1",
    r"(?<w>\w)\k<w>",
    r"(?<w>\w)\k'w'",
    r"(?<w>\w)\k{w}",
    r"(\w)\g1",
    r"(?i)(\w)\1",
    r"(?i)(?:(k)|(s)|(ß)|(Ω))(?:\1|\2|\3|\4)",
    r"(?:(a)|b)*\1",
    r"^(a|\1b)+$",
    r"(b?(?:(.)\1)?)+(?=.)",
    "(?>a+)b",
    "(?>a|ab)c",
    "a++b",
    "a*+a",
    "a?+b",
    "a{1,2}+b",
    "(?:ab){2,}+c",
    "(a*)*(?=b)",
    "(a*?)*(?=b)",
    "(a|b)+?(?=c)",
    "(?:(?=(a+))b?)+",
    "(?!(a)b)a",
    r"(?x) a (?= b ) # comment",
    r"(?U)a+(?=a)",
    "(?i:A)(?=b)",
    r"(?m)^\w+$(?!\z)",
    r"(?mR)^.+$(?=\r)",
    r"(?s).(?=.\z)",
    r"(?-u:\b\w+\b)(?= )",
    r"\b{start}\w(?=\w*\b{end})",
    r"\<\w(?=\w*\>)",
    r"\b{start-half}\w(?!\w)\b{end-half}",
    r"\B.(?=\B)",
    "[]a](?=[^]b])",
    "[^-](?=[-])",
    r"[#-[](?=[\w--[a]])",
    r"[\w&&[^a-c]~~[x]](?=.)",
    r"\x{1F600}(?=\u0020)",
    r"a\.b(?=\/)",
    "(?=a)|(?=b)",
    "(?:(?:a?){50}){50}(?=b)",
    "(?=.*a)(?=.*b)",
    r"(?=a)\1",
    r"(?=a)(b)\2",
    r"(?=a)\k<b>",
    r"(?=a)\k<b",
    "(?=a",
    "(?=a))",
    "(?=*)",
    "(?=a)(?P<n>b)(?P<n>c)",
    "(?=a)(?P<1>b)",
    "(?=a)[b",
    "(?=a)(?z)",
    r"(?=a)\q",
    r"(?=a)\p{Foo}",
    r"(?=a)b{2,1}",
    "(?=a)(?-u).",
    "(?(1)a|b)",
    r"a(?=b)\K",
    "a**",
    "a+++",
    "(?=a)b+{2}",
    "(?=(?:(?:ab){1000}){1000})",
    r"(?=\w{1000}){1000}",
];

const INPUTS: &[&str] = &[
    "",
    "abc",
    "foobar barfoo bazfoo foobaz",
    "aab aaab ab",
    "word word aa bb Kk sS ßẞ Ωω",
    "line one\r\nline two\r\n\nend",
    "a-b +b x1 😀 a.b/ ΑΒγ",
    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaac",
];

/// Texts that repeat a part, for searches long enough to remember places that
/// failed.
const LONG: &[(&str, usize)] = &[
    ("GET /orders USER=kim ", 40),
    ("aaaé", 150),
    ("ab a😀b\n", 60),
    ("aaaaaaaab\n", 70),
];

/// Patterns whose search fails at many places of the long texts.
const LONG_PATTERNS: &[&str] = &[
    "^(?=.*GET)(?=.*USER)(?=.*HOST)",
    "(?=.*GET)(?=.*USER)(?=.*HOST)",
    "(?=.*(GET))(?=.*HOST)",
    "orders(?!.*success)",
    "GET.*GET.*(?!x)HOST",
    "(?>a+)b(?=c)",
    r"(?<!x)\w++-",
    "(?:(?=a)|a)*b(?=c)",
    "(?>(?:a|é)+)b(?=c)",
    "(?=(?:a|é)*?b)x",
    "(?!(?:a|é|b)+$)c",
    r"(?:a{2,}|\s)+(?=x)",
    "(?:a*)*(?=x)",
    r"(?:\w+\s?)+(?=x)",
    r"(?:.|\n)*(?<=x)",
    r"(a+)+\1x",
    "(?<=a+b)c",
    "(?:a?){30}(?=x)",
    r"(?=(?:a??(?:c|))*(b))a{3}b\n\z",
];

const ALPHABET: &[&str] = &["a", "a", "b", "b", "c", "é", " ", "\n", "😀"];

pub(crate) fn write() {
    for pattern in PATTERNS {
        write_pattern(pattern, INPUTS.iter().map(|&input| input.to_owned()));
    }
    let long: Vec<String> = LONG.iter().map(|(part, n)| part.repeat(*n)).collect();
    for pattern in LONG_PATTERNS {
        write_pattern(pattern, long.iter().cloned());
    }
    let mut numbers = Generator(Numbers(0x6261_636b));
    for i in 0..GENERATED {
        let mut groups = 0;
        let pattern = numbers.alternation(3, &mut groups, false);
        let inputs: Vec<String> = (0..3).map(|_| numbers.text(9 + i % 3 * 30)).collect();
        write_pattern(&pattern, inputs.into_iter());
    }
}

fn write_pattern(pattern: &str, inputs: impl Iterator<Item = String>) {
    let mut limits = RegexLimits::default();
    limits.backtrack_steps = STEPS;
    let regex = match limits.backtracking(pattern) {
        Err(kind) => return println!("P\t{}\terror {}", json(pattern), kind_name(kind)),
        Ok(None) => return,
        Ok(Some(regex)) => regex,
    };
    let empty = if regex.can_match_empty() {
        "empty"
    } else {
        "nonempty"
    };
    println!("P\t{}\tok\t{empty}", json(pattern));
    for input in inputs {
        let mut spans = Spans::default();
        let mut steps = STEPS;
        let found = regex.find_at(&input, 0, &mut spans, &mut steps);
        let captures = match found {
            Err(_) => "\"limit\"".to_owned(),
            Ok(false) => "null".to_owned(),
            Ok(true) => {
                let groups: Vec<_> = (0..regex.group_names().len())
                    .map(|group| spans.get(group).map(|(start, end)| &input[start..end]))
                    .collect();
                serde_json::to_string(&groups).expect("captures as JSON")
            }
        };
        println!("I\t{}\t{captures}\t{}", json(&input), STEPS - steps);
    }
}

struct Generator(Numbers);

impl Generator {
    fn below(&mut self, n: usize) -> usize {
        let number = self.0.next().expect("number") >> 8;
        usize::try_from(number % n as u64).expect("small number")
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }

    fn text(&mut self, length: usize) -> String {
        (0..self.below(length))
            .map(|_| self.pick(ALPHABET))
            .collect()
    }

    fn alternation(&mut self, depth: usize, groups: &mut usize, is_behind: bool) -> String {
        let branches = if self.below(4) == 0 {
            2 + self.below(2)
        } else {
            1
        };
        (0..branches)
            .map(|_| {
                (0..=self.below(4))
                    .map(|_| self.repeated(depth, groups, is_behind))
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("|")
    }

    fn repeated(&mut self, depth: usize, groups: &mut usize, is_behind: bool) -> String {
        let atom = self.atom(depth, groups, is_behind);
        let operator = self.pick(&[
            "", "", "", "*", "+", "?", "*?", "+?", "??", "{1,2}", "{2}", "++", "*+", "?+", "{2,}",
        ]);
        atom + operator
    }

    fn atom(&mut self, depth: usize, groups: &mut usize, is_behind: bool) -> String {
        if depth == 0 || self.below(3) > 0 {
            if *groups > 0 && self.below(8) == 0 {
                return format!("\\{}", 1 + self.below(*groups));
            }
            return self
                .pick(&[
                    "a", "a", "a", "b", "b", "c", ".", "[ab]", "[^a]", r"\w", "^", "$", r"\b", "é",
                    "😀",
                ])
                .to_owned();
        }
        let kind = self.below(9);
        let is_behind = is_behind || kind >= 7;
        let inner = self.alternation(depth - 1, groups, is_behind);
        match kind {
            0 | 1 => {
                *groups += 1;
                format!("({inner})")
            }
            2 => format!("(?:{inner})"),
            3 | 4 => format!("(?={inner})"),
            5 => format!("(?!{inner})"),
            6 => format!("(?>{inner})"),
            7 => format!("(?<={inner})"),
            _ => format!("(?<!{inner})"),
        }
    }
}

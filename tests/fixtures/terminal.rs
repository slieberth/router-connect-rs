pub struct Fixture {
    pub name: &'static str,
    pub raw: &'static [u8],
    pub expected: &'static str,
}

pub const FIXTURES: &[Fixture] = &[
    Fixture { name: "bash", raw: b"whoami\r\n\x1b[?2004l\rtester\r\n\x1b[?2004htester@mock:~$ ", expected: "whoami\ntester\ntester@mock:~$ " },
    Fixture { name: "overwrite", raw: b"progress 100%\rDone\x1b[K\r\n", expected: "Done\n" },
    Fixture { name: "backspace", raw: b"abX\x08c\r\n", expected: "abc\n" },
    Fixture { name: "utf8", raw: b"Gr\xc3\xbc\xc3\x9fe \xe2\x82\xac\r\n", expected: "Grüße €\n" },
    Fixture { name: "osc", raw: b"\x1b]0;ignored title\x07hello\x1b]8;;https://example.invalid\x1b\\world\x1b]8;;\x1b\\\r\n", expected: "helloworld\n" },
    Fixture { name: "color", raw: b"\x1b[31mred\x1b[0m\r\n", expected: "red\n" },
    Fixture { name: "cursor", raw: b"abc\x1b[2DX\x1b[5GZ\r\n", expected: "aXc Z\n" },
    Fixture { name: "tab", raw: b"a\tb\r\n", expected: "a       b\n" },
    Fixture { name: "crlf", raw: b"one\r\ntwo\nthree\rX", expected: "one\ntwo\nXhree" },
    Fixture { name: "incomplete", raw: b"partial\x1b[31", expected: "partial" },
    Fixture { name: "invalid", raw: b"a\xe2\x82b\xff", expected: "a�b�" },
];

pub fn fixture(name: &str) -> Option<&'static Fixture> {
    FIXTURES.iter().find(|f| f.name == name)
}

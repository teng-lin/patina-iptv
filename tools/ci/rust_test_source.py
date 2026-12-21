"""Lexical masking shared by changed-test selection and admission."""
import re

# Mask comments and literals while preserving line numbers and byte offsets.
LITERAL_RE = re.compile(
    r"//[^\n]*"
    r"|/\*"
    r"|(?:br|cr|r)(#*)\""
    r"|(?:b|c)?\"(?:\\.|[^\"\\])*\""
    r"|b?'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F_]+\}|.)|[^'\\\n])'",
    re.S,
)


def mask_rust(source: str) -> str:
    """Replace comments and string/char literals with spaces, preserving newlines."""
    parts = []
    pos = 0
    while match := LITERAL_RE.search(source, pos):
        start, end = match.span()
        text = match[0]
        if text == "/*":
            depth = 1
            for tok in re.finditer(r"/\*|\*/", source[end:]):
                depth += 1 if tok[0] == "/*" else -1
                if depth == 0:
                    end += tok.end()
                    break
            else:
                end = len(source)
        elif match[1] is not None:
            tail = '"' + match[1]
            idx = source.find(tail, end)
            end = idx + len(tail) if idx != -1 else len(source)
        blank = re.sub(r"[^\n]", " ", source[start:end])
        if not text.startswith("/"):
            blank = "@" + blank[1:]
        parts.append(source[pos:start])
        parts.append(blank)
        pos = end
    parts.append(source[pos:])
    return "".join(parts)

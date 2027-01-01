"""Controlled PTY cell decoder shared by new mutation proofs. Original proof unchanged."""
import re

def rendered_screen(output, cols, rows):
    """Decode the controlled PTY's screen, including reused ANSI cells."""
    text = bytes(output).decode("utf-8", "replace")
    lines = [[" "] * cols for _ in range(rows)]
    x = y = i = 0
    while i < len(text):
        if text[i] == "\x1b":
            match = re.match(r"\x1b\[([0-?]*)([ -/]*)([@-~])", text[i:])
            if not match:
                break  # An incomplete escape will be decoded on the next read.
            raw, _, command = match.groups()
            values = [int(n or 0) for n in raw.split(";")] if not raw.startswith("?") else []
            n = (values[0] if values else 0) or 1
            if command in "Hf":
                y = n - 1
                x = ((values[1] if len(values) > 1 else 0) or 1) - 1
            elif command == "G": x = n - 1
            elif command == "A": y = max(0, y - n)
            elif command == "B": y += n
            elif command == "C": x += n
            elif command == "D": x = max(0, x - n)
            elif command == "K" and 0 <= y < rows:
                mode = values[0] if values else 0
                start, end = (0, cols) if mode == 2 else ((0, min(cols, x + 1)) if mode == 1 else (min(x, cols), cols))
                lines[y][start:end] = [" "] * (end - start)
            elif command == "J" and values and values[0] == 2:
                lines = [[" "] * cols for _ in range(rows)]
            i += len(match.group())
            continue
        char = text[i]
        if char == "\r": x = 0
        elif char == "\n": y += 1
        elif char == "\b": x = max(0, x - 1)
        elif char >= " ":
            if 0 <= y < rows and x < cols: lines[y][x] = char
            x += 1
        i += 1
    return ["".join(line) for line in lines]


assert rendered_screen(b"\x1b[2;1HStale\x1b[2;1HUn\x1b[2;4Hvailable",80,2)[1].startswith("Unavailable")

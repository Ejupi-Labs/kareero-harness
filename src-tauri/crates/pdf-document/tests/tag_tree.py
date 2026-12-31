"""The text of a PDF as its tag tree holds it, read with pypdf.

It is not run by itself: `measure_extraction.py` and its tests import it.

The tree gives the order of the pieces. A piece is one marked sequence of a
page; inside it the text stands in content order, turned round inside a
ReversedChars sequence, and replacement text takes the place of the glyphs it
covers, whether the page or an element of the tree carries it. Replacement text
of a sequence outside every piece counts only for a piece that sequence
encloses. The strings of one show operator are turned round together; separate
operators keep their order. Characters come from the character map of each
font, and the font is part of the graphics state which q saves and Q restores.

Nothing is reordered by direction: glyphs drawn from left to right for a
right-to-left word come out in that order unless the file says ReversedChars.
"""

import re

# Elements which stand inside the text of a block and do not end it.
INLINE = {"/Span", "/Link", "/Reference", "/Quote", "/Code", "/Em", "/Strong", "/Sub", "/Annot", "/Ruby", "/Warichu"}


def character_map(font):
    """The bytes of each code and the text of each code of one font."""
    width = 1
    if font["/Subtype"] == "/Type0":
        if font["/Encoding"] not in ("/Identity-H", "/Identity-V"):
            raise ValueError(f"the encoding {font['/Encoding']} is not read")
        width = 2
    texts = {}
    if "/ToUnicode" not in font:
        return width, texts
    source = font["/ToUnicode"].get_object().get_data().decode("latin-1")

    def decoded(hexadecimal):
        return bytes.fromhex("".join(hexadecimal.split())).decode("utf-16-be")

    hexadecimal = r"<([0-9A-Fa-f\s]*)>"
    for block in re.findall(r"beginbfchar(.*?)endbfchar", source, re.S):
        for code, text in re.findall(hexadecimal + r"\s*" + hexadecimal, block):
            texts[int(code, 16)] = decoded(text)
    for block in re.findall(r"beginbfrange(.*?)endbfrange", source, re.S):
        entry = hexadecimal + r"\s*" + hexadecimal + r"\s*(?:" + hexadecimal + r"|\[(.*?)\])"
        for first, last, start, listed in re.findall(entry, block, re.S):
            first, last = int(first, 16), int(last, 16)
            if listed:
                for offset, text in enumerate(re.findall(hexadecimal, listed)):
                    texts[first + offset] = decoded(text)
            else:
                start = decoded(start)
                for offset in range(last - first + 1):
                    texts[first + offset] = start[:-1] + chr(ord(start[-1]) + offset)
    return width, texts


def original_bytes(string):
    return string if isinstance(string, bytes) else string.original_bytes


def marked_texts(reader, page):
    """The text of every marked sequence of one page, by its number."""
    from pypdf.generic import ContentStream, DictionaryObject

    found, fonts = {}, {}
    # One frame for each open marked sequence: its number, whether its glyphs
    # are replaced, whether its strings are reversed.
    stack = [(None, False, False)]
    # Replacement text of a sequence outside every piece, with the depth of that
    # sequence: it is for a piece the sequence encloses, and ends with it.
    waiting = None

    def write(text):
        number = stack[-1][0]
        if number is not None:
            found[number] = found.get(number, "") + text

    def run(content, resources, inside_form, font):
        nonlocal waiting
        saved_fonts = []
        for operands, operator in ContentStream(content, reader).operations:
            if operator in (b"BMC", b"BDC"):
                number, replaced, reversed_ = stack[-1]
                reversed_ = reversed_ or operands[0] == "/ReversedChars"
                properties = operands[1] if operator == b"BDC" else DictionaryObject()
                if isinstance(properties, str):
                    properties = resources["/Properties"][properties]
                properties = properties.get_object()
                if "/MCID" in properties:
                    if inside_form:
                        raise ValueError("marked content numbered inside a form is not read")
                    number = int(properties["/MCID"])
                    found.setdefault(number, "")
                actual = properties.get("/ActualText")
                stack.append((number, replaced or actual is not None, reversed_))
                if actual is not None and not replaced:
                    if number is None:
                        waiting = (len(stack), str(actual))
                    else:
                        write(str(actual))
                elif waiting and number is not None:
                    write(waiting[1])
                    waiting = None
            elif operator == b"EMC":
                stack.pop()
                if waiting and len(stack) < waiting[0]:
                    waiting = None
            elif operator == b"q":
                saved_fonts.append(font)
            elif operator == b"Q":
                font = saved_fonts.pop()
            elif operator == b"Tf":
                font = character_map(resources["/Font"][operands[0]].get_object())
            elif operator in (b"Tj", b"TJ", b"'", b'"'):
                if stack[-1][1]:
                    continue
                strings = operands[0] if operator == b"TJ" else operands[-1:]
                width, texts = font
                glyphs = []
                for string in strings:
                    if isinstance(string, (str, bytes)):
                        data = original_bytes(string)
                        glyphs += [
                            texts.get(int.from_bytes(data[at : at + width], "big"), "\ufffd")
                            for at in range(0, len(data), width)
                        ]
                write("".join(reversed(glyphs) if stack[-1][2] else glyphs))
            elif operator == b"Do":
                form = resources["/XObject"][operands[0]].get_object()
                if form["/Subtype"] == "/Form":
                    inner = form.get("/Resources", resources)
                    run(form, inner.get_object(), True, font)

    contents = page.get_contents()
    if contents is not None:
        run(contents, page["/Resources"].get_object(), False, None)
    return found


def tag_texts(path):
    """The text of each block of the tag tree, in the order of the tree."""
    import pypdf

    reader = pypdf.PdfReader(path)
    catalogue = reader.trailer["/Root"].get_object()
    if "/StructTreeRoot" not in catalogue:
        return []
    root = catalogue["/StructTreeRoot"].get_object()
    roles = root.get("/RoleMap", {})
    pages = {page.indirect_reference.idnum: page for page in reader.pages}
    marked = {}

    def role(element):
        name, seen = element.get("/S"), set()
        while name in roles and name not in seen:
            seen.add(name)
            name = roles[name]
        return name

    def piece(number, page):
        if page not in marked:
            marked[page] = marked_texts(reader, pages[page])
        return marked[page].get(number, "")

    def children(element, page):
        """Each child as its text, or as an element with its page."""
        kids = element.get("/K")
        if kids is None:
            return
        kids = kids.get_object()
        for kid in kids if isinstance(kids, list) else [kids]:
            kid = kid.get_object()
            if isinstance(kid, int):
                yield piece(kid, page), None, page
                continue
            kind = kid.get("/Type")
            own = kid.raw_get("/Pg").idnum if "/Pg" in kid else page
            if kind == "/MCR":
                if "/Stm" in kid:
                    raise ValueError("marked content of a form is not read")
                yield piece(kid["/MCID"], own), None, own
            elif kind != "/OBJR":
                yield None, kid, own

    def inline_text(element, page):
        if "/ActualText" in element:
            return str(element["/ActualText"])
        return "".join(
            text if child is None else inline_text(child, own) for text, child, own in children(element, page)
        )

    blocks = []

    def walk(element, page):
        kids = list(children(element, page))
        if all(child is None or role(child) in INLINE for _, child, _ in kids):
            blocks.append(inline_text(element, page))
            return
        if "/ActualText" in element:
            blocks.append(str(element["/ActualText"]))
            return
        run = ""
        for text, child, own in kids:
            if child is None:
                run += text
            elif role(child) in INLINE:
                run += inline_text(child, own)
            else:
                blocks.append(run)
                run = ""
                walk(child, own)
        blocks.append(run)

    for _, child, own in children(root, None):
        if child is not None:
            walk(child, own)
    return [block for block in blocks if block.strip()]

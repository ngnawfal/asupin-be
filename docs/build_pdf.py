"""Builds docs/Asupin-Backend.pdf (project overview). Needs: pip install reportlab.

    python docs/build_pdf.py
"""
import html
import os
import re
import sys
from datetime import date

from reportlab.lib import colors
from reportlab.lib.enums import TA_LEFT
from reportlab.lib.pagesizes import A4
from reportlab.lib.styles import ParagraphStyle
from reportlab.lib.units import mm
from reportlab.pdfbase import pdfmetrics
from reportlab.pdfbase.pdfmetrics import stringWidth
from reportlab.pdfbase.ttfonts import TTFont
from reportlab.platypus import (
    BaseDocTemplate, Flowable, Frame, KeepTogether, PageBreak, PageTemplate,
    Paragraph, Preformatted, Spacer, Table, TableStyle,
)

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "Asupin-Backend.pdf")

# ---- fonts (Unicode: arrows, >=, middle dot) ------------------------------------------------
FONT_SETS = [
    ("C:/Windows/Fonts/segoeui.ttf", "C:/Windows/Fonts/segoeuib.ttf", "C:/Windows/Fonts/segoeuii.ttf", "C:/Windows/Fonts/consola.ttf"),
    ("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
     "/usr/share/fonts/truetype/dejavu/DejaVuSans-Oblique.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf"),
]
for reg, bold, ital, mono in FONT_SETS:
    if all(os.path.exists(p) for p in (reg, bold, ital, mono)):
        pdfmetrics.registerFont(TTFont("Body", reg))
        pdfmetrics.registerFont(TTFont("Body-Bold", bold))
        pdfmetrics.registerFont(TTFont("Body-Italic", ital))
        pdfmetrics.registerFont(TTFont("Mono", mono))
        pdfmetrics.registerFontFamily("Body", normal="Body", bold="Body-Bold", italic="Body-Italic", boldItalic="Body-Bold")
        break
else:
    sys.exit("No usable TTF font set found")

INK = colors.HexColor("#17201c")
MUTED = colors.HexColor("#5d6b64")
ACCENT = colors.HexColor("#1f7a5c")
ACCENT_LIGHT = colors.HexColor("#e5f2ec")
LINE = colors.HexColor("#d5ddd9")
SOFT = colors.HexColor("#f5f8f6")
WARN = colors.HexColor("#9a5b00")
WARN_BG = colors.HexColor("#fdf3e0")

W, H = A4
M = 18 * mm
CONTENT_W = W - 2 * M

body = ParagraphStyle("body", fontName="Body", fontSize=9.6, leading=14.2, textColor=INK, alignment=TA_LEFT, spaceAfter=5)
small = ParagraphStyle("small", parent=body, fontSize=8.3, leading=11.6, textColor=MUTED, spaceAfter=3)
h1 = ParagraphStyle("h1", fontName="Body-Bold", fontSize=18, leading=22, textColor=INK, spaceBefore=4, spaceAfter=3)
h1_kicker = ParagraphStyle("kick", fontName="Body-Bold", fontSize=8.5, leading=11, textColor=ACCENT, spaceAfter=1)
h2 = ParagraphStyle("h2", fontName="Body-Bold", fontSize=11.5, leading=15, textColor=INK, spaceBefore=8, spaceAfter=3)
cell = ParagraphStyle("cell", parent=body, fontSize=8.4, leading=11.4, spaceAfter=0)
cell_b = ParagraphStyle("cellb", parent=cell, fontName="Body-Bold")
cell_h = ParagraphStyle("cellh", parent=cell, fontName="Body-Bold", textColor=colors.white)
mono_cell = ParagraphStyle("monocell", parent=cell, fontName="Mono", fontSize=7.9, leading=11)
bullet = ParagraphStyle("bullet", parent=body, leftIndent=11, bulletIndent=1, spaceAfter=2.5)
code = ParagraphStyle("code", fontName="Mono", fontSize=8.2, leading=11.4, textColor=INK, backColor=SOFT,
                      borderPadding=(5, 6, 5, 6), spaceBefore=3, spaceAfter=8, leftIndent=6, rightIndent=6)


def P(t, s=body):
    return Paragraph(t, s)


def B(items):
    return [Paragraph(t, bullet, bulletText="•") for t in items]


def section(kicker, title):
    return [P(kicker.upper(), h1_kicker), P(title, h1), _rule(), Spacer(1, 4)]


class _Rule(Flowable):
    def wrap(self, aw, ah):
        self.w = aw
        return aw, 6

    def draw(self):
        self.canv.setStrokeColor(ACCENT)
        self.canv.setLineWidth(1.4)
        self.canv.line(0, 2, 34, 2)
        self.canv.setStrokeColor(LINE)
        self.canv.setLineWidth(0.6)
        self.canv.line(34, 2, self.w, 2)


def _rule():
    return _Rule()


def table(rows, widths, header=True, mono_cols=(), zebra=True):
    data = []
    for i, r in enumerate(rows):
        out = []
        for j, c in enumerate(r):
            if isinstance(c, Flowable) or not isinstance(c, str):
                out.append(c)
            elif header and i == 0:
                out.append(Paragraph(c, cell_h))
            elif j in mono_cols:
                out.append(Paragraph(c, mono_cell))
            else:
                out.append(Paragraph(c, cell))
        data.append(out)
    t = Table(data, colWidths=widths, repeatRows=1 if header else 0)
    st = [
        ("VALIGN", (0, 0), (-1, -1), "TOP"),
        ("LEFTPADDING", (0, 0), (-1, -1), 6), ("RIGHTPADDING", (0, 0), (-1, -1), 6),
        ("TOPPADDING", (0, 0), (-1, -1), 4), ("BOTTOMPADDING", (0, 0), (-1, -1), 4),
        ("LINEBELOW", (0, 0), (-1, -1), 0.4, LINE),
    ]
    if header:
        st += [("BACKGROUND", (0, 0), (-1, 0), ACCENT)]
    if zebra:
        for i in range(1 if header else 0, len(rows)):
            if (i % 2) == 0:
                st.append(("BACKGROUND", (0, i), (-1, i), SOFT))
    t.setStyle(TableStyle(st))
    return t


class Callout(Flowable):
    def __init__(self, text, kind="info"):
        super().__init__()
        self.kind = kind
        self.p = Paragraph(text, ParagraphStyle("co", parent=body, fontSize=9, leading=13, spaceAfter=0,
                                                textColor=INK))

    def wrap(self, aw, ah):
        self.aw = aw
        _, h = self.p.wrap(aw - 22, ah)
        self.h = h + 14
        return aw, self.h + 6

    def draw(self):
        c = self.canv
        bg, bar = (WARN_BG, WARN) if self.kind == "warn" else (ACCENT_LIGHT, ACCENT)
        c.setFillColor(bg)
        c.roundRect(0, 3, self.aw, self.h, 3, stroke=0, fill=1)
        c.setFillColor(bar)
        c.rect(0, 3, 3.2, self.h, stroke=0, fill=1)
        self.p.drawOn(c, 13, 3 + 7)


class Boxes(Flowable):
    """Row/columns of labelled boxes joined by arrows. nodes: {id: (col,row,title,subtitle,kind)}."""

    def __init__(self, nodes, edges, cols, rows, height, box_h=40):
        super().__init__()
        self.nodes, self.edges, self.cols, self.rows, self.hh, self.box_h = nodes, edges, cols, rows, height, box_h

    def wrap(self, aw, ah):
        self.aw = aw
        return aw, self.hh

    def _pos(self, col, row):
        gap = 16
        bw = (self.aw - gap * (self.cols - 1)) / self.cols
        rowgap = (self.hh - self.box_h * self.rows) / max(self.rows - 1, 1) if self.rows > 1 else 0
        x = col * (bw + gap)
        y = self.hh - self.box_h - row * (self.box_h + rowgap)
        return x, y, bw

    def _arrow(self, c, x1, y1, x2, y2, label=None):
        c.setStrokeColor(MUTED)
        c.setFillColor(MUTED)
        c.setLineWidth(1)
        c.line(x1, y1, x2, y2)
        import math
        a = math.atan2(y2 - y1, x2 - x1)
        s = 4.5
        c.saveState()
        p = c.beginPath()
        p.moveTo(x2, y2)
        p.lineTo(x2 - s * math.cos(a - 0.45), y2 - s * math.sin(a - 0.45))
        p.lineTo(x2 - s * math.cos(a + 0.45), y2 - s * math.sin(a + 0.45))
        p.close()
        c.drawPath(p, stroke=0, fill=1)
        c.restoreState()
        if label:
            c.setFont("Body", 7)
            c.setFillColor(MUTED)
            c.drawCentredString((x1 + x2) / 2, (y1 + y2) / 2 + 3, label)

    def draw(self):
        c = self.canv
        centers = {}
        for k, (col, row, title, sub, kind) in self.nodes.items():
            x, y, bw = self._pos(col, row)
            fill = {"main": ACCENT, "ext": WARN_BG, "data": SOFT}.get(kind, ACCENT_LIGHT)
            txt = colors.white if kind == "main" else INK
            c.setFillColor(fill)
            c.setStrokeColor(ACCENT if kind != "ext" else WARN)
            c.setLineWidth(0.8)
            c.roundRect(x, y, bw, self.box_h, 4, stroke=1, fill=1)
            c.setFillColor(txt)
            c.setFont("Body-Bold", 8.6)
            c.drawCentredString(x + bw / 2, y + self.box_h - 15, title)
            c.setFont("Body", 7.2)
            c.setFillColor(txt if kind == "main" else MUTED)
            for i, line in enumerate(sub.split("\n")):
                c.drawCentredString(x + bw / 2, y + self.box_h - 26 - i * 8.6, line)
            centers[k] = (x, y, bw)
        for a, b, label in self.edges:
            ax, ay, aw_ = centers[a]
            bx, by, bw_ = centers[b]
            if abs(ay - by) < 1:  # same row
                if ax < bx:
                    self._arrow(c, ax + aw_, ay + self.box_h / 2, bx - 1, by + self.box_h / 2, label)
                else:
                    self._arrow(c, ax, ay + self.box_h / 2, bx + bw_ + 1, by + self.box_h / 2, label)
            else:
                x1 = ax + aw_ / 2
                x2 = bx + bw_ / 2
                if by < ay:
                    self._arrow(c, x1, ay, x2, by + self.box_h + 1, label)
                else:
                    self._arrow(c, x1, ay + self.box_h, x2, by - 1, label)


# ---- page furniture -------------------------------------------------------------------------
def on_page(canv, doc):
    canv.saveState()
    if doc.page > 1:
        canv.setFont("Body", 7.8)
        canv.setFillColor(MUTED)
        canv.drawString(M, H - 11 * mm, "Asupin Backend · Dokumentasi fitur dan arsitektur")
        canv.drawRightString(W - M, 10 * mm, f"{doc.page}")
        canv.setStrokeColor(LINE)
        canv.setLineWidth(0.5)
        canv.line(M, H - 13 * mm, W - M, H - 13 * mm)
        canv.drawString(M, 10 * mm, "github.com/ngnawfal/asupin-be")
    canv.restoreState()


class Cover(Flowable):
    def wrap(self, aw, ah):
        self.aw = aw
        return aw, 92 * mm

    def draw(self):
        c = self.canv
        h = 92 * mm
        c.setFillColor(ACCENT)
        c.roundRect(0, h - 78 * mm, self.aw, 78 * mm, 6, stroke=0, fill=1)
        c.setFillColor(colors.white)
        c.setFont("Body-Bold", 9)
        c.drawString(10 * mm, h - 14 * mm, "DOKUMENTASI PROYEK · v0.1.0")
        c.setFont("Body-Bold", 38)
        c.drawString(10 * mm, h - 36 * mm, "Asupin Backend")
        c.setFont("Body", 13)
        c.drawString(10 * mm, h - 47 * mm, "Rekomendasi makanan sehat dan hemat untuk mahasiswa")
        c.setFont("Body", 10)
        c.drawString(10 * mm, h - 58 * mm, "Budget + lokasi + riwayat penyakit → menu terdekat yang terjangkau dan aman")
        c.setFont("Body", 9)
        c.drawString(10 * mm, h - 69 * mm, f"Per {date.today().strftime('%d %B %Y')}".replace("December", "Desember"))


# ---- Lampiran A: request/response reference, parsed from docs/API.md -------------------------
API_MD = os.path.join(os.path.dirname(os.path.abspath(__file__)), "API.md")
METHOD_COLORS = {"GET": ACCENT, "POST": colors.HexColor("#2b5fb3"), "PUT": WARN, "PATCH": WARN, "DELETE": colors.HexColor("#b3261e")}
code_style = ParagraphStyle("apicode", fontName="Mono", fontSize=6.9, leading=8.9, textColor=INK)
label_style = ParagraphStyle("apilabel", parent=body, fontName="Body-Bold", fontSize=8.4, leading=11, spaceBefore=5, spaceAfter=2)
desc_style = ParagraphStyle("apidesc", parent=body, fontSize=9, leading=12.6, spaceAfter=3)


def inline(t):
    t = html.escape(t.replace("\\|", "|"), quote=False)
    t = re.sub(r"`([^`]+)`", r"<font face='Mono'>\1</font>", t)
    t = re.sub(r"\*\*([^*]+)\*\*", r"<b>\1</b>", t)
    return t


_SCALAR = r'(?:"(?:[^"\\]|\\.)*"|-?\d[\d.eE+-]*|true|false|null)'
_SCALAR_ARRAY = re.compile(r"\[\n\s+(" + _SCALAR + r"(?:,\n\s+" + _SCALAR + r")*)\n\s*\]")


def compact_json(text, limit=96):
    """Put short arrays of plain values on one line (["a", "b"]) to save vertical space."""
    def one(m):
        items = re.split(r",\n\s+", m.group(1))
        joined = "[" + ", ".join(items) + "]"
        return joined if len(joined) <= limit else m.group(0)
    return _SCALAR_ARRAY.sub(one, text)


def wrap_code(text, size=6.9, width=CONTENT_W - 18):
    cw = stringWidth("M", "Mono", size)
    per = max(int(width / cw), 20)
    out = []
    for line in text.split("\n"):
        if len(line) <= per:
            out.append(line)
            continue
        indent = len(line) - len(line.lstrip(" "))
        first, rest = line[:per], line[per:]
        out.append(first)
        step = per - indent - 2
        while rest:
            out.append(" " * (indent + 2) + rest[:step])
            rest = rest[step:]
    return out


def code_blocks(text, bg=SOFT):
    lines = wrap_code(text)
    blocks = []
    for i in range(0, len(lines), 24):
        chunk = "\n".join(lines[i:i + 24])
        t = Table([[Preformatted(chunk, code_style)]], colWidths=[CONTENT_W])
        t.setStyle(TableStyle([("BACKGROUND", (0, 0), (-1, -1), bg), ("LEFTPADDING", (0, 0), (-1, -1), 8), ("RIGHTPADDING", (0, 0), (-1, -1), 6),
                               ("TOPPADDING", (0, 0), (-1, -1), 4 if i == 0 else 0), ("BOTTOMPADDING", (0, 0), (-1, -1), 4 if i + 24 >= len(lines) else 0)]))
        blocks.append(t)
    return blocks


def endpoint_header(method, path):
    chip = Paragraph(f"<font color='white'><b>{method}</b></font>", ParagraphStyle("chip", parent=cell_b, alignment=1, fontSize=8))
    pth = Paragraph(f"<b>{html.escape(path)}</b>", ParagraphStyle("pth", parent=mono_cell, fontSize=9, leading=12))
    t = Table([[chip, pth]], colWidths=[17 * mm, CONTENT_W - 17 * mm])
    t.setStyle(TableStyle([("BACKGROUND", (0, 0), (0, 0), METHOD_COLORS.get(method, ACCENT)), ("BACKGROUND", (1, 0), (1, 0), ACCENT_LIGHT),
                           ("VALIGN", (0, 0), (-1, -1), "MIDDLE"), ("TOPPADDING", (0, 0), (-1, -1), 4), ("BOTTOMPADDING", (0, 0), (-1, -1), 4),
                           ("LEFTPADDING", (1, 0), (1, 0), 8)]))
    return t


def md_table(rows):
    header, body_rows = rows[0], rows[1:]
    n = len(header)
    if n == 5:
        widths = [27 * mm, 13 * mm, 33 * mm, 13 * mm, CONTENT_W - 86 * mm]
    elif n == 4:
        widths = [38 * mm, 36 * mm, 13 * mm, CONTENT_W - 87 * mm]
    else:
        widths = [CONTENT_W / n] * n
    data = [[inline(c) for c in header]] + [[inline(c) for c in r] for r in body_rows]
    return table(data, widths)


def split_row(line):
    cells = re.split(r"(?<!\\)\|", line.strip().strip("|"))
    return [c.strip() for c in cells]


def api_appendix():
    if not os.path.exists(API_MD):
        print("warning: docs/API.md not found, skipping Lampiran A")
        return []
    src = open(API_MD, encoding="utf-8").read().split("\n")
    i = next(k for k, l in enumerate(src) if l.startswith("## Auth"))
    out = []
    out.append(PageBreak())
    out += section("Lampiran A", "Request dan response tiap endpoint")
    out.append(P("Tabel field diambil dari <font face='Mono'>docs/openapi.json</font>; contoh request dan response adalah <b>hasil panggilan nyata</b> ke API "
                 "dengan data seed demo (dibuat otomatis oleh <font face='Mono'>docs/gen_api_md.py</font>). Token dipersingkat dan daftar panjang dipotong menjadi dua item. "
                 "Teks <font face='Mono'>reason</font> dan balasan chat berasal dari LLM dan bisa berbeda tiap panggilan.", small))
    pending = []

    def flush():
        out.extend(pending)
        pending.clear()

    first_group = True
    while i < len(src):
        line = src[i]
        if line.startswith("## "):
            flush()
            if not first_group:
                out.append(Spacer(1, 4))
            first_group = False
            out.append(P(inline(line[3:]).upper(), h1_kicker))
            out.append(P(inline(line[3:]), h1))
            out.append(_rule())
            out.append(Spacer(1, 3))
        elif line.startswith("### "):
            flush()
            m = re.match(r"### `(\w+) (.+)`", line)
            out.append(Spacer(1, 7))
            out.append(KeepTogether([endpoint_header(m.group(1), m.group(2)), Spacer(1, 4)]))
        elif line.startswith("```"):
            lang = line[3:].strip()
            j = i + 1
            buf = []
            while not src[j].startswith("```"):
                buf.append(src[j])
                j += 1
            text = compact_json("\n".join(buf)) if lang == "json" else "\n".join(buf)
            blocks = code_blocks(text, ACCENT_LIGHT if lang == "http" else SOFT)
            out.append(KeepTogether(pending + blocks[:1]))
            pending.clear()
            out += blocks[1:]
            out.append(Spacer(1, 3))
            i = j
        elif line.startswith("|"):
            flush()
            j = i
            rows = []
            while j < len(src) and src[j].startswith("|"):
                if not re.match(r"^\|[-| ]+\|$", src[j]):
                    rows.append(split_row(src[j]))
                j += 1
            out.append(md_table(rows))
            out.append(Spacer(1, 4))
            i = j - 1
        elif line.startswith("> "):
            flush()
            out.append(Callout(inline(line[2:]), "info"))
        elif line.startswith("- **Auth:**"):
            out.append(P(inline(line[2:]), small))
        elif line.startswith("**Contoh**"):
            pending.append(P("Contoh (panggilan nyata)", label_style))
        elif re.match(r"^Response `(\d+)`", line):
            code = int(re.match(r"^Response `(\d+)`", line).group(1))
            col = "#1f7a5c" if code < 300 else "#9a5b00"
            lab = Paragraph(f"Response <font color='{col}'><b>{code}</b></font>", label_style)
            if src[i + 1].strip() == "" and src[i + 2].startswith("_(tanpa body)_"):
                out.append(KeepTogether(pending + [lab, P("(tanpa body)", small)]))
                pending.clear()
                i += 2
            else:
                pending.append(lab)
        elif line.startswith("Request body"):
            pending.append(P("Request body", label_style))
        elif line.startswith("**") and line.endswith("**") and len(line) > 4:
            pending.append(Paragraph(inline(line), ParagraphStyle("case", parent=label_style, textColor=ACCENT, spaceBefore=7)))
        elif line.strip() and not line.startswith("#") and not line.startswith("_("):
            flush()
            out.append(Paragraph(inline(line), desc_style))
        i += 1
    flush()
    return out



def build():
    doc = BaseDocTemplate(OUT, pagesize=A4, leftMargin=M, rightMargin=M, topMargin=20 * mm, bottomMargin=18 * mm,
                          title="Asupin Backend — Dokumentasi fitur dan arsitektur", author="Tim Asupin",
                          subject="REST API Asupin (Rust, Axum, PostgreSQL + PostGIS)")
    frame = Frame(M, 18 * mm, CONTENT_W, H - 38 * mm, id="f", leftPadding=0, rightPadding=0, topPadding=0, bottomPadding=0)
    doc.addPageTemplates([PageTemplate(id="p", frames=[frame], onPage=on_page)])
    s = []

    # ---------------- cover ----------------
    s.append(Cover())
    s.append(table([
        ["Repositori", "github.com/ngnawfal/asupin-be"],
        ["Base URL (dev)", "https://asupinbe.nawf.dev/api/v1"],
        ["Kontrak API", "docs/openapi.json (OpenAPI 3.1, 31 path, 35 operasi); Swagger UI di /docs (Basic Auth)"],
        ["Stack", "Rust · Axum 0.8 · SQLx · PostgreSQL 16 + PostGIS · utoipa · good_lp (ILP) · LLM API opsional"],
        ["Isi dokumen", "Alur utama, fitur, Medical Guard, mesin rekomendasi, Mode Tanggal Tua, AI, arsitektur, endpoint, keamanan, deploy, status pengujian, batasan, dan Lampiran A: request/response tiap endpoint"],
    ], [34 * mm, CONTENT_W - 34 * mm], header=False))
    s.append(PageBreak())

    # ---------------- 1. ringkasan ----------------
    s += section("01 · Ringkasan", "Apa itu Asupin dan masalah yang diselesaikan")
    s.append(P("Mahasiswa yang menjaga budget harian sering makan tanpa tahu apakah menu itu cukup gizi, dan yang punya riwayat "
               "penyakit (maag, diabetes, hipertensi, alergi) berisiko memilih makanan yang salah. Asupin menjawab satu pertanyaan: "
               "<b>\"Dengan uang segini dan di sini, saya sebaiknya makan apa?\"</b>"))
    s.append(P("Backend ini menerima budget dan lokasi GPS dari aplikasi, mencari warung di sekitar, membuang menu yang melebihi budget atau "
               "melanggar riwayat kesehatan user, lalu mengurutkan sisanya berdasarkan kecocokan gizi, harga, dan jarak."))
    s.append(P("Prinsip desain", h2))
    s += B([
        "<b>Keselamatan ditentukan aturan, bukan AI.</b> Medical Guard adalah rule engine deterministik yang bisa diaudit. Alergi selalu mengecualikan menu.",
        "<b>Data kita sendiri adalah sumber kebenaran</b> untuk harga, menu, dan gizi. Lokasi dan kandidat dicari lewat PostGIS di database sendiri.",
        "<b>AI hanya pelengkap.</b> Ia memilih dan menjelaskan dari kandidat yang sudah lolos filter, tidak bisa menambah menu atau mengubah harga dan gizi. Jika AI gagal, hasil biasa tetap dikirim.",
        "<b>Jujur soal ketidakpastian.</b> Menu tanpa data bahan berstatus <i>belum terverifikasi</i> (<font face='Mono'>medical_safe: null</font>), tidak pernah dianggap aman. Estimasi AI dan porsi dari foto selalu ditandai dan menunggu konfirmasi user.",
        "<b>Privasi.</b> Data kesehatan hanya dapat diakses pemiliknya, akun bisa dihapus beserta seluruh datanya, dan foto dibersihkan dari metadata.",
    ])

    # ---------------- 2. alur ----------------
    s.append(P("Alur utama (MVP)", h2))
    nodes = {
        "a": (0, 0, "1 · Register", "nama, tgl lahir, TB/BB\nkegiatan, riwayat penyakit", "side"),
        "b": (1, 0, "2 · Dashboard", "user isi budget\napp kirim lat/lng", "side"),
        "c": (2, 0, "3 · Mesin rekomendasi", "radius → budget → Medical\nGuard → skor → top 5", "main"),
        "d": (3, 0, "4 · Tracker", "Catat ke Tracker\nsisa budget dan gizi", "side"),
    }
    s.append(Boxes(nodes, [("a", "b", ""), ("b", "c", ""), ("c", "d", "")], cols=4, rows=1, height=52, box_h=46))
    s.append(Spacer(1, 6))
    s += B([
        "<b>Register</b> (<font face='Mono'>POST /auth/register</font>): akun, profil tubuh, dan riwayat penyakit dibuat dalam satu transaksi database. Respons memuat token dan target gizi (BMR, TDEE, makro).",
        "<b>Dashboard</b> (<font face='Mono'>GET /dashboard/summary</font>): konsumsi hari ini dibanding target, sisa budget harian dan mingguan, satu rekomendasi, satu tips.",
        "<b>Rekomendasi</b> (<font face='Mono'>POST /recommendations/search</font>): body <font face='Mono'>{budget_idr, lat, lng}</font>; hasilnya lima menu dengan alasan dan peringatan medis.",
        "<b>Tracker</b> (<font face='Mono'>POST /tracker/log</font>): gizi dan harga menu diambil server dari database, klien tidak bisa mengubahnya. <font face='Mono'>recommendation_id</font> mencatat pilihan user untuk preferensi berikutnya.",
    ])
    s.append(PageBreak())

    # ---------------- 3. fitur ----------------
    s += section("02 · Fitur", "Yang sudah ada di backend")
    rows = [["Fitur", "Apa yang dilakukan", "Endpoint utama"],
            ["Auth", "Register satu langkah, login, login Google (verifikasi JWKS), refresh token sekali pakai, logout. Argon2id untuk password.", "/auth/register, /login, /google, /refresh, /logout"],
            ["Profil dan Medical Guard", "Profil gizi, ubah sebagian (berat, budget, tujuan), ganti riwayat penyakit dan alergi, pengingat makan. Target dihitung ulang saat ulang tahun.", "/profile, /profile/nutri-setup, /profile/medical, /profile/reminders"],
            ["Rekomendasi budget", "Cari menu terdekat, saring budget dan kesehatan, beri skor, diversifikasi, dengan fallback bertahap.", "/recommendations/search, /today"],
            ["LokaMakan", "Warung terdekat (urut jarak, filter harga, aman saja, tag, kata kunci, paginasi), detail warung dan menu dengan label medis per menu.", "/lokamakan/nearby, /vendors/{id}, /menus/{id}"],
            ["Tracker dan dashboard", "Catat, koreksi, hapus makan; total harian; sisa budget dan gizi; dashboard satu panggilan.", "/tracker/log, /tracker/logs, /dashboard/summary"],
            ["Laporan mingguan", "Rata-rata kalori dan protein vs target, total belanja vs budget, skor konsistensi, 1–3 saran berbasis aturan.", "/reports/weekly"],
            ["Mode Tanggal Tua", "Rencana menu 1–14 hari dari warung terdekat dan resep masak kos dengan ILP; relaksasi batas kalori bila perlu.", "/planner/survival-mode, /latest"],
            ["Asisten AI", "Catat makanan dari teks bebas, dan chat meminta rekomendasi. Hanya memilih dari kandidat yang sudah lolos filter.", "/ai/food-text, /ai/chat"],
            ["Quick Food Scan", "Foto → deteksi makanan → porsi → gizi → peringatan medis → konfirmasi jadi catatan.", "/ai/food-scan, /confirm"],
            ["Edukasi", "Tips gizi dipersonalisasi (kondisi +2, tujuan +1, terbaru), bookmark.", "/education/tips, /bookmarks"],
            ["Akun", "Hapus akun dan semua datanya (termasuk foto scan).", "DELETE /account"]]
    s.append(table(rows, [31 * mm, 87 * mm, CONTENT_W - 118 * mm], mono_cols=(2,)))

    # ---------------- 4. Medical Guard ----------------
    s.append(PageBreak())
    s += section("03 · Medical Guard", "Aturan kesehatan yang bisa diaudit")
    s.append(P("Aturan disimpan di tabel <font face='Mono'>guard_rules</font> (kondisi atau alergen → tag bahan → aksi), dimuat ke memori dan disegarkan tiap 10 menit. "
               "Tag menu diwarisi dari komposisi bahannya (<font face='Mono'>menu_components → food_item_tags</font>)."))
    s.append(table([
        ["Kondisi / alergen", "Tag bahan", "Aksi", "Kunci aturan"],
        ["Maag / GERD", "pedas", "kurangi skor 0,6 + peringatan", "avoid_spicy"],
        ["Maag / GERD", "asam", "kurangi skor 0,5 + peringatan", "avoid_high_acid"],
        ["Maag / GERD", "digoreng", "kurangi skor 0,2", "limit_fried"],
        ["Diabetes", "tinggi gula", "<b>keluarkan</b>", "avoid_high_sugar"],
        ["Diabetes", "karbo olahan", "kurangi skor 0,3", "limit_refined_carb"],
        ["Darah tinggi", "tinggi natrium", "kurangi skor 0,5", "limit_sodium"],
        ["Kolesterol tinggi", "digoreng / lemak jenuh", "kurangi skor 0,4 / 0,5", "avoid_fried_chol, limit_saturated_fat"],
        ["Asam urat", "tinggi purin", "kurangi skor 0,6", "limit_purine"],
        ["Alergi kacang, seafood, telur, susu", "mengandung alergen", "<b>selalu keluarkan</b> (dijaga CHECK constraint)", "exclude_peanut, _seafood, _egg, _milk"],
    ], [38 * mm, 33 * mm, 49 * mm, CONTENT_W - 120 * mm], mono_cols=(3,)))
    s.append(Spacer(1, 4))
    s += B([
        "Hasil per menu: <font face='Mono'>medical_safe</font> = <b>true</b> (lolos), <b>false</b> (melanggar aturan keluarkan), atau <b>null</b> (belum terverifikasi karena tidak ada data bahan).",
        "Lencana seperti \"Aman Maag\" hanya muncul untuk menu yang terverifikasi aman bagi kondisi itu.",
        "Setiap respons yang memuat info medis menyertakan <i>disclaimer</i>: informasi bukan pengganti saran dokter atau ahli gizi.",
    ])
    s.append(Spacer(1, 8))

    # ---------------- 5. mesin gizi dan rekomendasi ----------------
    s += section("04 · Mesin gizi dan rekomendasi", "Cara angka dan peringkat dihitung")
    s.append(P("Target gizi", h2))
    s.append(P("Rumus Mifflin-St Jeor dihitung dalam <font face='Mono'>f64</font> dan dibulatkan hanya saat disimpan. Usia dihitung dari tanggal lahir setiap kali, tidak disimpan."))
    s.append(Paragraph("BMR pria = 10·BB + 6,25·TB − 5·usia + 5      BMR wanita = … − 161<br/>TDEE = BMR × faktor aktivitas (1,2 · 1,375 · 1,55 · 1,725 · 1,9)<br/>target = TDEE + tujuan (cutting −300 · maintain 0 · bulking +300)", code))
    s.append(table([
        ["Tujuan", "Protein", "Lemak", "Karbo"],
        ["maintain", "20 % kalori", "30 %", "sisa"],
        ["cutting", "min(2,0 g/kg, 30 % kalori)", "25 %", "sisa"],
        ["bulking", "1,8 g/kg", "25 %", "sisa"],
    ], [32 * mm, 62 * mm, 30 * mm, CONTENT_W - 124 * mm]))
    s.append(P("Contoh dari blueprint (pria, 65 kg, 170 cm, 21 tahun, aktivitas ringan): BMR 1.612,5 (bukan 1.620 seperti di dokumen awal), "
               "TDEE 2.217, makro 277 g karbo, 111 g protein, 74 g lemak. Di bawah 18 tahun, defisit cutting dibatasi TDEE − 200.", small))

    s.append(P("Pipeline rekomendasi", h2))
    s.append(table([
        ["#", "Langkah", "Detail"],
        ["1", "Konteks", "Sisa kebutuhan hari ini dari catatan makan. Slot makan dari jam lokal: Pagi &lt; 10.00, Siang 10.00–15.00, Malam sesudahnya."],
        ["2", "Kebutuhan per makan", "sisa ÷ jumlah makan tersisa (Pagi 3, Siang 2, Malam 1), minimal 300 kkal dan 12 g protein."],
        ["3", "Kandidat", "PostGIS <font face='Mono'>ST_DWithin</font> dalam radius, <font face='Mono'>price ≤ budget</font>, tersedia, warung buka (jam buka per hari)."],
        ["4", "Medical Guard", "Buang menu aksi keluarkan; menu lain membawa penalti dan peringatan."],
        ["5", "Skor 0–1", "0,40·gizi + 0,25·budget + 0,20·kedekatan + 0,15·preferensi − penalti medis."],
        ["6", "Diversifikasi", "Maksimal 2 menu per warung, urut skor, ambil sejumlah <font face='Mono'>limit</font> (default 5)."],
        ["7", "Fallback", "Hasil &lt; 3 → radius 1,5 → 3 → 5 km (<font face='Mono'>radius_expanded</font>); kosong → resep masak kos (<font face='Mono'>home_recipes</font>); tetap kosong → <font face='Mono'>budget_too_low</font> + harga termurah yang aman."],
        ["8", "Catat", "Permintaan disimpan (<font face='Mono'>recommendation_requests</font>); pilihan user nanti mengisi preferensi."],
    ], [8 * mm, 33 * mm, CONTENT_W - 41 * mm]))
    s.append(P("Komponen skor", h2))
    s += B([
        "<b>Gizi</b> = 1 − rata-rata |kebutuhan − menu| / kebutuhan untuk kalori dan protein (dibatasi 0–1).",
        "<b>Budget</b> = 1 − 0,8 × harga / budget (menu yang pas dengan budget tetap bernilai 0,2).",
        "<b>Kedekatan</b> = exp(−jarak / 800 m).   <b>Preferensi</b> = frekuensi makan di warung itu 30 hari terakhir, dinormalisasi (0 untuk user baru).",
        "Validasi input: budget Rp3.000–500.000; lat −11 sampai 6, lng 95 sampai 141; radius 100–5.000 m; limit 1–20; 30 permintaan per menit per user.",
    ])
    s.append(Spacer(1, 8))

    # ---------------- 6. survival ----------------
    s += section("05 · Mode Tanggal Tua", "Rencana hemat untuk akhir bulan")
    s.append(P("User memasukkan sisa uang dan jumlah hari (1–14). Opsi berupa menu warung terdekat (radius 2 km) ditambah resep masak kos "
               "(difilter ada atau tidaknya rice cooker), semuanya sudah lolos Medical Guard. Solver memilih satu opsi untuk tiap hari dan slot."))
    s += B([
        "<b>Tujuan:</b> memaksimalkan skor gizi, dengan sedikit pinalti harga sebagai pemutus seri agar lebih hemat.",
        "<b>Batasan:</b> total harga ≤ sisa budget; per hari kalori ≥ batas dan protein ≥ 0,8 g/kg; menu yang sama maksimal sekali sehari dan dua kali selama rencana.",
        "<b>Batas kalori bertahap:</b> 0,8 × TDEE → 0,7 × TDEE → BMR. Tidak pernah di bawah BMR. Bila perlu relaksasi, <font face='Mono'>relaxed: true</font> beserta catatan. Aturan variasi dilepas lebih dulu sebelum gizi dikurangi.",
        "<b>Jika tetap tidak mungkin:</b> HTTP 422 <font face='Mono'>INFEASIBLE_PLAN</font> dengan <font face='Mono'>details.min_budget_needed_idr</font>, hasil solve tanpa batas budget yang meminimalkan harga.",
        "<b>Performa:</b> opsi dipangkas ke 60 teratas per slot sebelum masuk solver microlp; dijalankan di thread terpisah dengan batas 3 detik.",
    ])
    s.append(Callout("Contoh demo: Rp60.000 untuk 3 hari dengan rice cooker menghasilkan rencana Rp56.000 tanpa mengulang menu dalam satu hari (tiap menu maksimal dua kali selama rencana), sekitar 1.920–1.950 kkal per hari, dihitung dalam kurang dari satu detik.", "info"))

    # ---------------- 7. AI ----------------
    s.append(Spacer(1, 6))
    _j = len(s)
    s += section("06 · Asisten AI", "Memakai LLM tanpa memberinya kendali atas data")
    s.append(P("LLM dihubungkan lewat API berformat OpenAI (Groq, OpenAI, OpenRouter, dan sejenisnya) atau Anthropic. Aktif jika <font face='Mono'>LLM_ENABLED=true</font>; "
               "jika mati, fitur AI menjawab 503 dan fitur lain tetap normal."))
    nodes = {
        "u": (0, 0, "App", "pesan + GPS", "side"),
        "be": (1, 0, "Backend", "cari, saring, skor\n(terima lat, lng)", "main"),
        "db": (1, 1, "PostGIS", "menu, harga, gizi", "data"),
        "ai": (2, 0, "LLM", "pilih + jelaskan\n(hanya lihat kandidat)", "ext"),
    }
    s.append(Boxes(nodes, [("u", "be", ""), ("be", "db", "query"), ("be", "ai", "")], cols=3, rows=2, height=104, box_h=40))
    _blk2 = s[_j:]
    del s[_j:]
    s.append(KeepTogether(_blk2))
    s.append(Spacer(1, 8))
    s.append(table([
        ["Endpoint", "Cara kerja", "Pagar pengaman"],
        ["/ai/chat", "BE menjalankan pipeline rekomendasi (lokasi + budget) untuk mendapat hingga 8 kandidat. LLM menerima pesan user dan kandidat itu, lalu membalas dengan teks dan daftar <font face='Mono'>menu_id</font>.",
         "<font face='Mono'>menu_id</font> di luar kandidat dibuang. Harga dan gizi selalu dari database. Koordinat, nama, dan email tidak dikirim ke LLM. Gagal atau timeout → rekomendasi biasa (<font face='Mono'>ai_used: false</font>). Larangan saran medis di prompt."],
        ["/ai/food-text", "LLM menguraikan teks (\"nasi goreng telur + es teh manis\") menjadi item dengan gram. Setiap item dicocokkan ke tabel TKPI lewat kemiripan nama (pg_trgm) atau kata terkandung.",
         "Cocok → gizi dari database + Medical Guard (<font face='Mono'>source: database</font>). Tidak cocok → estimasi AI, ditandai <font face='Mono'>ai_estimate</font> dan <font face='Mono'>medical_safe: null</font>. Angka tidak masuk akal dibuang. Selalu <font face='Mono'>needs_confirmation</font>."],
    ], [26 * mm, 77 * mm, CONTENT_W - 103 * mm], mono_cols=(0,)))
    s.append(P("Batas pemakaian AI: 30 permintaan per jam per user. Timeout 15 detik untuk fitur AI dan 4 detik untuk penulisan ulang alasan di rekomendasi (agar dashboard tidak melambat).", small))
    s.append(Spacer(1, 8))

    s += section("07 · Quick Food Scan", "Dari foto ke catatan makan")
    s.append(table([
        ["#", "Langkah", "Catatan"],
        ["1", "Upload", "<font face='Mono'>multipart</font> field <font face='Mono'>image</font>, JPEG/PNG/WebP, maks 5 MB dan 8.000 piksel; format dicek dari magic bytes, bukan content-type."],
        ["2", "Sanitasi dan simpan", "Gambar di-decode lalu di-encode ulang JPEG (EXIF/GPS hilang), disimpan ke S3-compatible atau folder lokal."],
        ["3", "Deteksi", "Detector sidecar HTTP (Python/Ultralytics) atau ONNX in-process; dibatasi semaphore."],
        ["4", "Porsi", "Rasio luas kotak item terhadap piring (kelas <i>plate</i> atau gabungan item × 1,15): kecil &lt; 0,12 ≤ sedang &lt; 0,25 ≤ besar → 0,7 / 1,0 / 1,4 × porsi standar."],
        ["5", "Gizi dan medis", "Label model dipetakan ke tabel makanan (TKPI) lalu dievaluasi Medical Guard. Item &lt; 0,5 confidence ditandai <font face='Mono'>low_confidence</font>."],
        ["6", "Konfirmasi", "<font face='Mono'>POST /ai/food-scan/{id}/confirm</font>: user mengoreksi item atau gram dan mengisi harga; catatan makan dibuat. Koreksi disimpan untuk retraining; konfirmasi hanya sekali."],
    ], [8 * mm, 34 * mm, CONTENT_W - 42 * mm]))
    s.append(Callout("Status: alur lengkap sudah dites dengan detector tiruan. Model YOLO dan dataset belum tersedia, sehingga di server dev <font face='Mono'>DETECTOR=none</font> dan endpoint scan menjawab 503. Porsi dari foto 2D hanyalah estimasi, karena itu konfirmasi wajib.", "warn"))

    # ---------------- 8. arsitektur ----------------
    s.append(Spacer(1, 6))
    _i = len(s)
    s += section("08 · Arsitektur", "Struktur kode dan alur data")
    nodes = {
        "app": (0, 0, "Aplikasi mobile", "", "side"),
        "cf": (1, 0, "Cloudflare Tunnel", "asupinbe.nawf.dev", "ext"),
        "api": (2, 0, "api (Axum)", "routes, auth, OpenAPI", "main"),
        "dom": (3, 0, "domain", "logika murni, tanpa IO", "side"),
        "db": (2, 1, "db (SQLx)", "repository", "side"),
        "pg": (3, 1, "PostgreSQL + PostGIS", "data utama", "data"),
        "vis": (1, 1, "vision", "YOLO, porsi", "side"),
        "llm": (0, 1, "LLM / detector", "layanan luar", "ext"),
    }
    s.append(Boxes(nodes, [("app", "cf", ""), ("cf", "api", ""), ("api", "dom", ""), ("api", "db", ""), ("db", "pg", ""), ("api", "vis", ""), ("vis", "llm", "")],
                   cols=4, rows=2, height=108, box_h=42))
    _blk = s[_i:]
    del s[_i:]
    s.append(KeepTogether(_blk))
    s.append(Spacer(1, 4))
    s.append(table([
        ["Bagian", "Isi"],
        ["crates/domain", "Gizi, Medical Guard, skor rekomendasi, jam buka, solver ILP, laporan. Murni, mudah dites."],
        ["crates/db", "Repository SQLx (query runtime). Enum dibaca sebagai teks; geography via ST_X/ST_Y dan ST_MakePoint."],
        ["crates/vision", "Letterbox, decode YOLOv8 + NMS, porsi, sanitasi gambar, detector HTTP dan ONNX (feature <font face='Mono'>onnx</font>)."],
        ["crates/api", "Axum, JWT/Argon2, error envelope, rate limit, OpenAPI (utoipa), layer LLM, penyimpanan scan."],
        ["tools/seeder", "Migrasi dan data demo: 51 bahan, 30 warung, 100 menu, 23 resep, 24 tips, akun demo."],
        ["migrations/", "Skema lengkap + data referensi Medical Guard."],
    ], [32 * mm, CONTENT_W - 32 * mm], mono_cols=(0,)))
    s.append(Spacer(1, 8))

    # ---------------- 9. endpoint ----------------
    s += section("09 · Referensi API", "Daftar endpoint (prefix /api/v1)")
    s.append(P("Konvensi: sukses <font face='Mono'>{status:\"success\", data}</font>; error <font face='Mono'>{status:\"error\", error:{code, message, fields?, details?}}</font>. "
               "JSON snake_case, uang integer Rupiah (<font face='Mono'>*_idr</font>), ID berupa UUID. Kolom Auth <b>Ya</b> = wajib header <font face='Mono'>Authorization: Bearer</font>. Contoh request dan response lengkap ada di <b>Lampiran A</b>."))
    ep = [
        ("POST", "/auth/register", "", "Daftar satu langkah"), ("POST", "/auth/login", "", "Login email + password"),
        ("POST", "/auth/google", "", "Login Google ID token"), ("POST", "/auth/refresh", "", "Rotasi refresh token"), ("POST", "/auth/logout", "", "Cabut refresh token"),
        ("GET", "/meta/register-options", "", "Opsi form register"), ("GET", "/meta/medical-options", "", "Chip kondisi dan alergi"),
        ("GET", "/profile", "Ya", "Profil + riwayat + target"), ("PATCH", "/profile", "Ya", "Ubah sebagian, hitung ulang target"),
        ("POST", "/profile/nutri-setup", "Ya", "Buat/hitung ulang profil"), ("PUT", "/profile/medical", "Ya", "Ganti kondisi dan alergi"),
        ("GET/PUT", "/profile/reminders", "Ya", "Pengingat makan"), ("DELETE", "/account", "Ya", "Hapus akun dan data"),
        ("GET", "/dashboard/summary", "Ya", "Ringkasan hari ini"),
        ("GET", "/lokamakan/nearby", "Ya", "Warung terdekat"), ("GET", "/lokamakan/vendors/{id}", "Ya", "Detail warung + menu"), ("GET", "/lokamakan/menus/{id}", "Ya", "Detail menu"),
        ("POST", "/recommendations/search", "Ya", "Rekomendasi dari budget input"), ("GET", "/recommendations/today", "Ya", "Dari sisa budget harian"),
        ("POST", "/tracker/log", "Ya", "Catat makan"), ("GET", "/tracker/logs", "Ya", "Catatan satu hari"), ("PATCH/DELETE", "/tracker/logs/{id}", "Ya", "Koreksi / hapus"),
        ("POST", "/planner/survival-mode", "Ya", "Rencana Mode Tanggal Tua"), ("GET", "/planner/survival-mode/latest", "Ya", "Rencana terakhir"),
        ("POST", "/ai/chat", "Ya", "Chat rekomendasi"), ("POST", "/ai/food-text", "Ya", "Catat dari teks"),
        ("POST", "/ai/food-scan", "Ya", "Scan foto"), ("POST", "/ai/food-scan/{scan_id}/confirm", "Ya", "Konfirmasi scan"),
        ("GET", "/education/tips", "Ya", "Tips personal"), ("GET", "/education/bookmarks", "Ya", "Tips tersimpan"), ("POST/DELETE", "/education/tips/{id}/bookmark", "Ya", "Simpan / hapus bookmark"),
        ("GET", "/reports/weekly", "Ya", "Laporan mingguan"),
        ("GET", "/health, /ready (root)", "", "Liveness dan readiness"),
    ]
    s.append(table([["Metode", "Path", "Auth", "Fungsi"]] + [[m, p, a, f] for m, p, a, f in ep],
                   [24 * mm, 68 * mm, 12 * mm, CONTENT_W - 104 * mm], mono_cols=(0, 1)))
    s.append(Spacer(1, 6))
    s.append(table([
        ["Kode error", "HTTP", "Arti"],
        ["VALIDATION_ERROR", "422", "Input tidak valid; <font face='Mono'>fields</font> berisi pesan per kolom"],
        ["UNAUTHORIZED / FORBIDDEN / NOT_FOUND", "401 / 403 / 404", "Token salah, akses ditolak, data tidak ada"],
        ["CONFLICT", "409", "Mis. email sudah terdaftar, scan sudah dikonfirmasi"],
        ["PROFILE_REQUIRED", "409", "Akun belum punya profil gizi (mis. dari Google); arahkan ke /profile/nutri-setup"],
        ["RATE_LIMITED", "429", "Kena batas permintaan"],
        ["INFEASIBLE_PLAN", "422", "Budget tidak cukup; <font face='Mono'>details.min_budget_needed_idr</font>"],
        ["UNAVAILABLE / INTERNAL", "503 / 500", "Fitur luar tidak aktif atau gagal / kesalahan server"],
    ], [58 * mm, 28 * mm, CONTENT_W - 86 * mm], mono_cols=(0,)))
    s.append(Spacer(1, 8))

    # ---------------- 10. keamanan ----------------
    s += section("10 · Keamanan dan privasi", "Data kesehatan diperlakukan sebagai data sensitif")
    s.append(table([
        ["Area", "Penerapan"],
        ["Autentikasi", "Access token JWT HS256 (15 menit); refresh token acak sekali pakai (30 hari), hanya hash SHA-256 yang disimpan. Password Argon2id; login memakai verifikasi tiruan agar waktu respons tidak membocorkan email yang terdaftar."],
        ["Otorisasi", "Setiap query data user dibatasi oleh ID dari token. Tes memastikan user lain mendapat 404 saat mengubah atau menghapus catatan orang lain."],
        ["Validasi", "Semua input divalidasi (format, rentang, kode penyakit terhadap tabel master). Error memakai amplop seragam dan tidak membocorkan detail internal."],
        ["Rate limit", "/auth/* 10 per menit per IP; rekomendasi 30 per menit per user; AI 30 per jam; scan 20 per jam. IP klien dari X-Forwarded-For hanya bila <font face='Mono'>TRUST_PROXY=true</font>."],
        ["Privasi data", "DELETE /account menghapus semua data (cascade) dan foto scan. EXIF/GPS dibuang dari foto. Foto scan dihapus setelah 90 hari kecuali user menyetujui pemakaian untuk training."],
        ["LLM", "Hanya kandidat menu dan kode kondisi medis yang dikirim; tanpa nama, email, atau koordinat. Output LLM divalidasi dan tidak dipercaya."],
        ["Konfigurasi", "Secret dari environment. Server menolak start bila JWT_SECRET &lt; 32 karakter, atau docs aktif saat APP_ENV=production. Docs di luar lokal wajib Basic Auth (perbandingan waktu-konstan)."],
        ["Server", "API hanya mendengarkan 127.0.0.1; satu-satunya jalur masuk adalah Cloudflare Tunnel. Service berjalan sebagai user non-login dengan sandbox systemd dan batas memori 512 MB."],
    ], [30 * mm, CONTENT_W - 30 * mm]))

    # ---------------- 11. deploy ----------------
    s.append(Spacer(1, 8))
    s += section("11 · Deploy dan operasi", "Lingkungan dev yang sedang berjalan")
    s.append(table([
        ["Item", "Nilai"],
        ["Server", "Ubuntu 24.04, 2 vCPU, 2 GB RAM; berbagi dengan aplikasi lain (tunnel dan layanan lain tidak disentuh)"],
        ["Layanan", "asupin-api.service (127.0.0.1:8091), cloudflared-asupin.service, PostgreSQL 16 + PostGIS 3.4"],
        ["Domain", "https://asupinbe.nawf.dev lewat Cloudflare Tunnel (remotely managed), record CNAME ter-proxy"],
        ["Build", "Cross-compile dengan <font face='Mono'>cargo zigbuild</font> (x86_64-unknown-linux-gnu, glibc 2.35) karena RAM server terbatas"],
        ["Rahasia", "/etc/asupin/asupin.env (root:asupin, 0640), dibuat acak di server; tidak ada di repositori"],
        ["Update", "Unggah binary baru, ganti di /opt/asupin/bin, restart service; migrasi berjalan saat start"],
        ["Docs", "Swagger UI /docs dan /openapi.json aktif di host dev di balik Basic Auth (APP_ENV=dev); kontrak juga ada di docs/openapi.json"],
    ], [26 * mm, CONTENT_W - 26 * mm]))
    s.append(P("Skrip dan unit systemd ada di folder <font face='Mono'>deploy/</font>; panduan lengkap di <font face='Mono'>deploy/README.md</font>.", small))
    s.append(Spacer(1, 8))

    # ---------------- 12. pengujian ----------------
    s += section("12 · Pengujian dan status verifikasi", "Apa yang sudah dibuktikan, apa yang belum")
    s.append(P("Pada eksekusi terakhir, 99 tes otomatis lulus: 42 di <font face='Mono'>domain</font>, 18 di <font face='Mono'>vision</font>, 17 unit di <font face='Mono'>api</font>, dan 22 tes HTTP end-to-end "
               "yang berjalan ke PostgreSQL + PostGIS sungguhan (database sementara per tes). <font face='Mono'>cargo fmt</font> dan <font face='Mono'>clippy -D warnings</font> bersih."))
    s.append(table([
        ["Area", "Status", "Bukti / catatan"],
        ["Register, login, refresh, logout, validasi", "<b>Terverifikasi</b>", "Tes HTTP termasuk rotasi token dan amplop error"],
        ["Rekomendasi, Medical Guard, fallback", "<b>Terverifikasi</b>", "Alergi dikeluarkan, peringatan GERD, menu tanpa data = null, radius dan budget fallback"],
        ["Tracker, dashboard, laporan, edukasi", "<b>Terverifikasi</b>", "Gizi dari server, isolasi antar user, perhitungan harian dan mingguan"],
        ["Mode Tanggal Tua", "<b>Terverifikasi</b>", "Layak, tak layak + min budget, filter rice cooker; contoh blueprint &lt; 1 detik"],
        ["Hapus akun", "<b>Terverifikasi</b>", "Cascade ke semua tabel milik user"],
        ["Asisten AI (food-text, chat)", "<b>Terverifikasi</b>", "Tes dengan LLM tiruan; dicoba juga ke API LLM nyata (lokal dan lewat domain)"],
        ["Food scan", "Sebagian", "Alur dites dengan detector tiruan; belum dengan model YOLO nyata"],
        ["Inferensi ONNX", "<b>Belum</b>", "Hanya lolos kompilasi; ONNX Runtime tidak tersedia di lingkungan build"],
        ["Penyimpanan S3/MinIO", "<b>Belum</b>", "Kode ada; tes memakai penyimpanan memori dan folder lokal"],
        ["Login Google", "<b>Belum</b>", "Butuh Client ID nyata untuk dites"],
        ["Load test (k6/oha), Docker", "<b>Belum</b>", "Target p95 nearby &lt; 150 ms belum diukur; Docker tidak ada di mesin pengembangan"],
    ], [52 * mm, 24 * mm, CONTENT_W - 76 * mm]))

    s.append(Spacer(1, 8))
    s += section("13 · Batasan dan langkah berikutnya", "Yang perlu diketahui sebelum dipakai pengguna sungguhan")
    s += B([
        "<b>Data demo sintetis.</b> Warung, harga, dan gizi di folder seed bukan hasil survei. Ganti dengan data TKPI Kemenkes dan survei warung nyata, dan minta ahli gizi meninjau aturan Medical Guard.",
        "<b>Cakupan warung.</b> Hanya warung yang ada di database yang bisa direkomendasikan. Opsi tambahan: mengimpor warung dari OpenStreetMap (gratis; di area demo ada sekitar 64 tempat makan, tanpa harga) atau Google Places (berbayar, ada batasan penyimpanan). Keduanya tidak menyediakan harga dan gizi, sehingga harus diberi label belum terverifikasi.",
        "<b>Link peta.</b> Menambahkan <font face='Mono'>maps_url</font> (tautan Google Maps tanpa API key) pada hasil rekomendasi adalah perubahan kecil yang belum dikerjakan.",
        "<b>Rate limiter</b> berjalan di memori satu proses; untuk banyak instance perlu Redis.",
        "<b>Akun demo</b> (<font face='Mono'>demo@asupin.id</font>) ada di server dev dan harus dihapus sebelum ada pengguna sungguhan.",
        "<b>Model scan.</b> Perlu dataset lauk warteg berlabel dan pelatihan YOLO di luar backend sebelum fitur scan bisa diaktifkan.",
        "<b>Admin data warung.</b> Belum ada modul admin atau crowdsourcing untuk mengisi dan memverifikasi harga warung.",
    ])
    s += api_appendix()
    doc.build(s)
    print("wrote", OUT)


if __name__ == "__main__":
    build()

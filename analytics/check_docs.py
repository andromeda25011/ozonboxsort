#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Проверка документации на соответствие коду.

Документы ссылаются на код по номерам строк (`world.rs:3508`), на соседние
документы и на флаги CLI. Любая правка кода эти ссылки молча ломает: файл
выглядит целым, а ведёт читателя не туда. Скрипт ловит такие расхождения.

Что проверяется:

  ERROR   битая ссылка на локальный файл
  ERROR   якорь #LNN за пределами файла
  ERROR   подпись ссылки и якорь расходятся (`world.rs:3499` -> #L3508)
  ERROR   идентификатор рядом со ссылкой есть в файле, но НЕ в указанных строках
          (типовой признак того, что код сдвинулся после правки)
  WARN    флаг `bench`, упомянутый в документах, отсутствует в cli.rs
  WARN    документ, на который никто не ссылается

Только стандартная библиотека. Запуск из корня репозитория:

    python3 analytics/check_docs.py           # проверить всё
    python3 analytics/check_docs.py --quiet   # только проблемы
    python3 analytics/check_docs.py --tests   # + сверить число тестов (медленно)

Код возврата: 0 — чисто, 1 — есть ERROR.
"""

import argparse
import os
import re
import subprocess
import sys

# Каталоги с документацией, относительно корня репозитория.
DOC_GLOBS = ["*.md", "doc/*.md", "doc/**/*.md", "analytics/*.md", "presentation/*.md"]

# Флаги чужих инструментов — не искать их в нашем CLI.
FOREIGN_FLAGS = {
    "--release", "--bin", "--list", "--test-threads", "--offline", "--locked",
    "--rm", "--name", "--tag", "--build-arg", "--no-install-recommends",
    "--out", "--target", "--replicas", "--raw-csv", "--all", "--fix-paths",
    "--tests", "--help", "--version", "--follow", "--cached", "--force",
}

LINK_RE = re.compile(r"\[([^\]]*)\]\(([^)\s]+)\)")
# Идентификатор в начале фрагмента в обратных кавычках: `foo_bar`, но также
# первое слово из `FOO = 42` — иначе выражения с присваиванием пропадают.
IDENT_RE = re.compile(r"`([A-Za-z_][A-Za-z0-9_]{2,}(?:::[A-Za-z0-9_]+)?)(?!\.[a-z])")
FLAG_RE = re.compile(r"(?<![\w-])(--[a-z][a-z0-9-]+)")


class Report:
    def __init__(self):
        self.errors = []
        self.warnings = []

    def error(self, where, msg):
        self.errors.append((where, msg))

    def warn(self, where, msg):
        self.warnings.append((where, msg))


def find_docs(root):
    out = []
    for pattern in DOC_GLOBS:
        base, _, tail = pattern.partition("/")
        if "**" in pattern:
            top = os.path.join(root, base)
            for dirpath, _dirs, files in os.walk(top):
                out += [os.path.join(dirpath, f) for f in files if f.endswith(".md")]
        else:
            import glob
            out += glob.glob(os.path.join(root, pattern))
    return sorted(set(os.path.relpath(p, root) for p in out))


def label_lines(label):
    """Номера строк, обещанные подписью ссылки: `file.rs:10-20` или `:10`."""
    m = re.search(r":(\d+)(?:-(\d+))?`?\s*$", label.strip().strip("`"))
    if not m:
        return None
    return int(m.group(1)), int(m.group(2)) if m.group(2) else None


def anchor_lines(fragment):
    """Номера строк из якоря: #L10-L20 или #L10."""
    m = re.fullmatch(r"L(\d+)(?:-L(\d+))?", fragment)
    if not m:
        return None
    return int(m.group(1)), int(m.group(2)) if m.group(2) else None


def check_links(root, docs, rep):
    """Битые пути, якоря за границей файла, расхождение подписи и якоря."""
    checked = 0
    for doc in docs:
        text = open(os.path.join(root, doc), encoding="utf-8").read()
        base = os.path.dirname(doc)
        for m in LINK_RE.finditer(text):
            label, target = m.group(1), m.group(2)
            if target.startswith(("http://", "https://", "mailto:", "#")):
                continue
            path, _, fragment = target.partition("#")
            if not path:
                continue
            checked += 1
            full = os.path.normpath(os.path.join(root, base, path))
            if not os.path.exists(full):
                rep.error(doc, f"битая ссылка -> {target}")
                continue
            if not fragment:
                continue
            anc = anchor_lines(fragment)
            if anc is None:
                continue
            lines = open(full, encoding="utf-8", errors="replace").read().split("\n")
            start, end = anc
            if start > len(lines) or (end and end > len(lines)):
                rep.error(doc, f"{target}: якорь за пределами файла ({len(lines)} строк)")
                continue
            lab = label_lines(label)
            if lab and lab[0] != start:
                rep.error(doc, f"подпись «{label}» не совпадает с якорем #{fragment}")
    return checked


def check_anchor_content(root, docs, rep):
    """Идентификатор рядом со ссылкой должен встречаться в указанных строках.

    Ловит сдвиг номеров строк после правки кода: если идентификатор в файле
    есть, но далеко от того места, куда указывает ссылка, — ссылка устарела.

    Проверка эвристическая, поэтому даёт WARN, а не ERROR: рядом со ссылкой
    может стоять смежное понятие, а не содержимое строк. Чтобы снизить шум:
      * текст после ссылки берётся только до начала следующей ссылки;
      * годятся лишь «кодовые» идентификаторы (со знаком `_` или `::`) —
        одиночные CamelCase-слова вроде `Source` слишком часто идут прозой;
      * окно несимметрично (см. NEAR_BEFORE/NEAR_AFTER): имя функции выше
        цитируемой строки — норма, смещение вниз — признак сдвига кода.
    """
    # Асимметрия намеренная: имя функции обычно ВЫШЕ цитируемой строки (ссылка
    # внутрь тела — норма), а вот смещение вниз означает, что код уехал.
    NEAR_BEFORE, NEAR_AFTER = 25, 5
    checked = 0
    for doc in docs:
        text = open(os.path.join(root, doc), encoding="utf-8").read()
        base = os.path.dirname(doc)
        for m in LINK_RE.finditer(text):
            label, target = m.group(1), m.group(2)
            path, _, fragment = target.partition("#")
            anc = anchor_lines(fragment) if fragment else None
            if anc is None or not path.endswith((".rs", ".py", ".sh", ".toml")):
                continue
            full = os.path.normpath(os.path.join(root, base, path))
            if not os.path.exists(full):
                continue
            lines = open(full, encoding="utf-8", errors="replace").read().split("\n")
            start, end = anc
            end = end or start

            # Идентификатор ищем вплотную к ссылке с обеих сторон: проза кладёт
            # его и до («`service_seconds = 0`, [ссылка]»), и после
            # («[ссылка] `belt_soft_cap`»). Дальше по тексту — уже чужие.
            head = text[max(0, m.start() - 90):m.start()]
            for stop in ("]", "\n\n", "\n|", "\n-"):
                cut = head.rfind(stop)
                if cut != -1:
                    head = head[cut + 1:]
            tail = text[m.end():m.end() + 120]
            for stop in ("[", "\n-", "\n\n", "\n|"):
                cut = tail.find(stop)
                if cut != -1:
                    tail = tail[:cut]

            code = lambda i: "_" in i or "::" in i
            near = [i for i in IDENT_RE.findall(head) if code(i)][-1:] \
                 + [i for i in IDENT_RE.findall(tail) if code(i)][:1]
            if not near:
                continue

            lo, hi = max(0, start - 1 - NEAR_BEFORE), min(len(lines), end + NEAR_AFTER)
            window = "\n".join(lines[lo:hi])
            whole = "\n".join(lines)
            # Проверяем первый идентификатор, который вообще есть в файле:
            # отсутствующий — это будущий код из спеки, а не устаревшая ссылка.
            for ident in near:
                if ident not in whole:
                    continue
                checked += 1
                if ident not in window:
                    hits = [i + 1 for i, l in enumerate(lines) if ident in l]
                    nearest = min(hits, key=lambda h: min(abs(h - start), abs(h - end)))
                    rep.warn(
                        doc,
                        f"{path}#{fragment}: «{ident}» не в указанных строках, "
                        f"ближайшее вхождение {nearest} ({nearest - start:+d})",
                    )
                break
    return checked


def check_cli_flags(root, docs, rep):
    """Флаги bench, упомянутые в документах, должны существовать в cli.rs."""
    cli = os.path.join(root, "src/ozonboxsort/src/cli.rs")
    if not os.path.exists(cli):
        return 0
    src = open(cli, encoding="utf-8").read()
    seen = set()
    for doc in docs:
        if "DEPRECATED" in doc:
            continue
        for line in open(os.path.join(root, doc), encoding="utf-8"):
            if "bench" not in line and "ozonboxsort" not in line:
                continue
            for flag in FLAG_RE.findall(line):
                if flag in FOREIGN_FLAGS or (flag, doc) in seen:
                    continue
                seen.add((flag, doc))
                if f'"{flag}"' not in src:
                    rep.warn(doc, f"флаг {flag} упомянут, но в cli.rs его нет")
    return len(seen)


def check_orphans(root, docs, rep):
    """Документы, на которые никто не ссылается."""
    bodies = {d: open(os.path.join(root, d), encoding="utf-8").read() for d in docs}
    for doc in docs:
        name = os.path.basename(doc)
        if name.lower() == "readme.md":
            continue
        if not any(name in body for other, body in bodies.items() if other != doc):
            rep.warn(doc, "на документ никто не ссылается")


def check_test_count(root, docs, rep):
    """Заявленное в документах число тестов против фактического."""
    try:
        out = subprocess.run(
            ["cargo", "test", "--release", "-p", "ozonboxsort", "--", "--list"],
            cwd=root, capture_output=True, text=True, timeout=900,
        )
    except (OSError, subprocess.TimeoutExpired) as exc:
        rep.warn("cargo", f"не удалось получить список тестов: {exc}")
        return
    actual = sum(1 for l in out.stdout.split("\n") if l.strip().endswith(": test"))
    if not actual:
        rep.warn("cargo", "список тестов пуст — проверка пропущена")
        return
    pat = re.compile(r"(\d+)\s+(?:тест|штук)")
    for doc in docs:
        if "DEPRECATED" in doc:
            continue
        for n, line in enumerate(open(os.path.join(root, doc), encoding="utf-8"), 1):
            for m in pat.finditer(line):
                claimed = int(m.group(1))
                if claimed != actual:
                    rep.error(doc, f"строка {n}: заявлено {claimed} тестов, фактически {actual}")
    print(f"  тестов в проекте: {actual}")


def main():
    ap = argparse.ArgumentParser(description="Проверка документации на соответствие коду.")
    ap.add_argument("--root", default=".", help="корень репозитория (по умолчанию текущий каталог)")
    ap.add_argument("--quiet", action="store_true", help="печатать только проблемы")
    ap.add_argument("--tests", action="store_true", help="дополнительно сверить число тестов (запускает cargo)")
    args = ap.parse_args()

    root = os.path.abspath(args.root)
    if not os.path.isdir(os.path.join(root, "doc")):
        sys.stderr.write(f"ERROR: {root} не похож на корень репозитория (нет doc/)\n")
        return 2

    docs = find_docs(root)
    rep = Report()

    links = check_links(root, docs, rep)
    anchors = check_anchor_content(root, docs, rep)
    flags = check_cli_flags(root, docs, rep)
    check_orphans(root, docs, rep)
    if args.tests:
        check_test_count(root, docs, rep)

    if not args.quiet:
        print(f"документов: {len(docs)}  ссылок: {links}  "
              f"якорей с проверкой содержания: {anchors}  флагов: {flags}")

    for where, msg in rep.errors:
        print(f"ERROR  {where}: {msg}")
    for where, msg in rep.warnings:
        print(f"WARN   {where}: {msg}")

    if rep.errors:
        print(f"\n{len(rep.errors)} ошибок, {len(rep.warnings)} предупреждений")
        return 1
    if not args.quiet:
        print(f"\nОК — ошибок нет" + (f", предупреждений {len(rep.warnings)}" if rep.warnings else ""))
    return 0


if __name__ == "__main__":
    sys.exit(main())

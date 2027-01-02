#!/usr/bin/env python3
"""Audit built-in vision models against packages/providers/models/src/sight.rs.

    python3 scripts/sight_report.py [--markdown]
    python3 scripts/sight_report.py --snapshot /tmp/sight-before.json
    python3 scripts/sight_report.py --before /tmp/sight-before.json --markdown

Reads FAMILIES directly from packages/providers/models/src/sight.rs (and the fallback
SIDE/AREA from packages/providers/kit/src/sight.rs when present), resolves every usable
vision model in packages/providers/models/data/ using the same rules as build.rs, and
reports new, removed, unmapped, and unreached sight families.
"""
import argparse
import ast
import copy
import json
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
DEFAULT_CRATE = ROOT / "packages/providers/models"
NOT_INHERITED = frozenset({"id", "benchmarks", "license", "links", "weights"})
USAGE = (
    "usage: python3 scripts/sight_report.py "
    "[--snapshot PATH] [--before PATH] [--markdown] [--crate PATH]"
)


def _strip_comment(line):
    in_str = None
    escaped = False
    for idx, ch in enumerate(line):
        if escaped:
            escaped = False
            continue
        if in_str == '"' and ch == "\\":
            escaped = True
            continue
        if ch in ('"', "'"):
            if in_str is None:
                in_str = ch
            elif in_str == ch:
                in_str = None
        elif ch == "#" and in_str is None:
            return line[:idx]
    return line


def _split_top(text, sep=","):
    parts, cur, depth, in_str, escaped = [], [], 0, None, False
    for ch in text:
        if escaped:
            cur.append(ch)
            escaped = False
            continue
        if in_str == '"' and ch == "\\":
            cur.append(ch)
            escaped = True
            continue
        if ch in ('"', "'"):
            if in_str is None:
                in_str = ch
            elif in_str == ch:
                in_str = None
            cur.append(ch)
            continue
        if in_str is None:
            if ch in "[{":
                depth += 1
            elif ch in "]}":
                depth -= 1
            elif ch == sep and depth == 0:
                parts.append("".join(cur).strip())
                cur = []
                continue
        cur.append(ch)
    tail = "".join(cur).strip()
    if tail:
        parts.append(tail)
    return parts


def _parse_toml_value(raw):
    val = raw.strip()
    if not val:
        return ""
    if (val[0] == '"' and val[-1] == '"') or (val[0] == "'" and val[-1] == "'"):
        if val[0] == '"':
            return json.loads(val)
        return val[1:-1]
    if val == "true":
        return True
    if val == "false":
        return False
    if val[0] == "[" and val[-1] == "]":
        return [_parse_toml_value(item) for item in _split_top(val[1:-1]) if item]
    if val[0] == "{" and val[-1] == "}":
        table = {}
        for item in _split_top(val[1:-1]):
            if "=" not in item:
                continue
            k, v = item.split("=", 1)
            _set_dotted(table, k.strip(), _parse_toml_value(v))
        return table
    num = val.replace("_", "")
    try:
        return int(num)
    except ValueError:
        try:
            return float(num)
        except ValueError:
            return val


def _set_dotted(target, dotted_key, value):
    keys = [k.strip().strip('"').strip("'") for k in dotted_key.split(".")]
    at = target
    for key in keys[:-1]:
        nxt = at.get(key)
        if not isinstance(nxt, dict):
            nxt = {}
            at[key] = nxt
        at = nxt
    at[keys[-1]] = value


def _fallback_toml_loads(text):
    """Minimal TOML reader for Python <3.11 without tomli, covering models.dev files."""
    root = {}
    current = root
    lines = text.splitlines()
    idx = 0
    while idx < len(lines):
        line = _strip_comment(lines[idx]).strip()
        idx += 1
        if not line:
            continue
        if line.startswith("[[") and line.endswith("]]"):
            keys = [k.strip().strip('"').strip("'") for k in line[2:-2].split(".")]
            at = root
            for key in keys[:-1]:
                at = at.setdefault(key, {})
            arr = at.setdefault(keys[-1], [])
            item = {}
            arr.append(item)
            current = item
            continue
        if line.startswith("[") and line.endswith("]"):
            keys = [k.strip().strip('"').strip("'") for k in line[1:-1].split(".")]
            at = root
            for key in keys:
                nxt = at.get(key)
                if not isinstance(nxt, dict):
                    nxt = {}
                    at[key] = nxt
                at = nxt
            current = at
            continue
        if "=" not in line:
            continue
        key, rhs = line.split("=", 1)
        rhs = rhs.strip()
        if rhs.startswith('"""') or rhs.startswith("'''"):
            quote = rhs[:3]
            buf = [rhs[3:]]
            while quote not in buf[-1] and idx < len(lines):
                buf.append(lines[idx])
                idx += 1
            joined = "\n".join(buf)
            _set_dotted(current, key.strip(), joined.split(quote, 1)[0])
            continue
        while rhs and (rhs.count("[") > rhs.count("]") or rhs.count("{") > rhs.count("}")) and idx < len(lines):
            rhs += " " + _strip_comment(lines[idx]).strip()
            idx += 1
        _set_dotted(current, key.strip(), _parse_toml_value(rhs))
    return root


def toml_loader():
    """tomllib (Python 3.11+), else tomli, else the built-in minimal TOML reader."""
    try:
        import tomllib
        return tomllib.loads
    except ModuleNotFoundError:  # Python before 3.11
        try:
            import tomli
            return tomli.loads
        except ModuleNotFoundError:
            return _fallback_toml_loads


def eval_int(expr):
    """Evaluate a constant integer arithmetic expression from Rust source."""
    node = ast.parse(expr.strip(), mode="eval").body

    def walk(n):
        if isinstance(n, ast.Constant) and isinstance(n.value, int):
            return n.value
        if isinstance(n, ast.BinOp):
            left, right = walk(n.left), walk(n.right)
            if isinstance(n.op, ast.Mult):
                return left * right
            if isinstance(n.op, ast.Add):
                return left + right
            if isinstance(n.op, ast.Sub):
                return left - right
        raise ValueError(f"unsupported integer expression: {expr!r}")

    return walk(node)


def parse_families(sight_rs):
    """Read the ordered FAMILIES table from packages/providers/models/src/sight.rs."""
    text = sight_rs.read_text(encoding="utf-8")
    match = re.search(r"const\s+FAMILIES\s*:\s*\[[^\]]+\]\s*=\s*\[(.*?)\];", text, re.S)
    if not match:
        raise ValueError(f"FAMILIES table not found in {sight_rs}")
    body = re.sub(r"//[^\n]*", "", match.group(1))
    rows = []
    for part, side, area in re.findall(r'\(\s*"([^"]+)"\s*,\s*([^,]+?)\s*,\s*([^)]+?)\s*\)', body):
        rows.append({
            "part": part,
            "side": eval_int(side),
            "area": eval_int(area),
            "area_expr": " ".join(area.split()),
        })
    if not rows:
        raise ValueError(f"no family rows parsed from {sight_rs}")
    return rows


def parse_defaults(crate):
    """Read SIDE and AREA fallbacks from packages/providers/kit/src/sight.rs if present."""
    kit_sight = crate.parent / "kit/src/sight.rs"
    if not kit_sight.is_file():
        return {"side": 2576, "area": 1568 * 1568}
    text = kit_sight.read_text(encoding="utf-8")
    side = re.search(r"pub\s+const\s+SIDE\s*:\s*u32\s*=\s*([^;]+);", text)
    area = re.search(r"pub\s+const\s+AREA\s*:\s*u32\s*=\s*([^;]+);", text)
    return {
        "side": eval_int(side.group(1)) if side else 2576,
        "area": eval_int(area.group(1)) if area else 1568 * 1568,
    }


def merged(base, over):
    """models.dev's merge: tables key by key, arrays and values replaced."""
    out = {key: copy.deepcopy(value) for key, value in base.items()}
    for key, value in over.items():
        if isinstance(value, dict) and isinstance(out.get(key), dict):
            out[key] = merged(out[key], value)
        else:
            out[key] = copy.deepcopy(value)
    return out


def resolved(lab, own):
    """Resolve a provider model over its base lab model as build.rs does."""
    clean_lab = {k: v for k, v in lab.items() if k != "schema" and k not in NOT_INHERITED}
    clean_own = {
        k: v for k, v in own.items()
        if k not in ("schema", "base_model", "base_model_omit")
    }
    model = merged(clean_lab, clean_own) if clean_lab else copy.deepcopy(clean_own)
    for dotted in own.get("base_model_omit", []):
        *parents, last = dotted.split(".")
        at = model
        for part in parents:
            at = at.get(part) if isinstance(at, dict) else None
        if isinstance(at, dict):
            at.pop(last, None)
    if "modalities" in own:
        model["modalities"] = copy.deepcopy(own["modalities"])
    return model


def usable(model):
    tools = model.get("capabilities", {}).get("tools", {})
    output = model.get("modalities", {}).get("output", [])
    return (
        model.get("type", "chat") == "chat"
        and tools.get("supported") is True
        and "text" in output
        and model.get("status") != "deprecated"
        and not model.get("v2_only")
    )


def takes(model, kind):
    inputs = model.get("modalities", {}).get("input", [])
    return any(isinstance(item, str) and item.startswith(kind) for item in inputs)


def normalize_name(model_id):
    """Normalize a model id exactly as sight.rs::of does."""
    return model_id.rsplit("/", 1)[-1].lower().replace(".", "-")


def match_family(name, families):
    for row in families:
        if row["part"] in name:
            return row
    return None


def scan_catalog(crate):
    """Collect all usable built-in vision models and match them against sight.rs."""
    sight_rs = crate / "src/sight.rs"
    providers_dir = crate / "data/providers"
    labs_dir = crate / "data/models"
    if not sight_rs.is_file() or not providers_dir.is_dir():
        raise FileNotFoundError(
            f"{crate} does not contain src/sight.rs and data/providers/"
        )

    load_toml = toml_loader()
    families = parse_families(sight_rs)
    defaults = parse_defaults(crate)

    lab_cache = {}
    by_name = {}
    reached = set()

    for provider_dir in sorted(p for p in providers_dir.iterdir() if p.is_dir()):
        provider = provider_dir.name
        models_dir = provider_dir / "models"
        if not models_dir.is_dir():
            continue
        for path in sorted(models_dir.rglob("*.toml")):
            own = load_toml(path.read_text(encoding="utf-8"))
            base = own.get("base_model")
            lab = {}
            if base:
                if base not in lab_cache:
                    lab_path = labs_dir / f"{base.replace(':', '%3A')}.toml"
                    lab_cache[base] = (
                        load_toml(lab_path.read_text(encoding="utf-8"))
                        if lab_path.is_file()
                        else {}
                    )
                lab = lab_cache[base]
            model = resolved(lab, own)
            if not usable(model) or not takes(model, "image"):
                continue

            rel = path.relative_to(models_dir).with_suffix("").as_posix()
            model_id = rel.replace("%3A", ":")
            name = normalize_name(model_id)
            row = match_family(name, families)
            if row:
                reached.add(row["part"])
            entry = by_name.get(name)
            release_date = str(model.get("release_date") or "")
            family = str(model.get("family") or "")
            pdf = takes(model, "application/pdf")
            if entry is None:
                by_name[name] = {
                    "name": name,
                    "family": family,
                    "release_date": release_date,
                    "providers": [provider],
                    "ids": [f"{provider}/{model_id}"],
                    "matched": row["part"] if row else None,
                    "side": row["side"] if row else defaults["side"],
                    "area": row["area"] if row else defaults["area"],
                    "pdf": pdf,
                }
            else:
                if provider not in entry["providers"]:
                    entry["providers"].append(provider)
                entry["ids"].append(f"{provider}/{model_id}")
                if release_date > entry["release_date"]:
                    entry["release_date"] = release_date
                if not entry["family"] and family:
                    entry["family"] = family
                entry["pdf"] = entry["pdf"] or pdf

    for entry in by_name.values():
        entry["providers"].sort()
        entry["ids"].sort()

    unreached = [row["part"] for row in families if row["part"] not in reached]
    return {
        "defaults": defaults,
        "families": families,
        "unreached": unreached,
        "models": dict(sorted(by_name.items())),
    }


def fmt_limit(side, area):
    root = int(area ** 0.5)
    if root * root == area:
        return f"{side} px / {root}²"
    if area % (28 * 28) == 0:
        return f"{side} px / {area // (28 * 28)}×28²"
    return f"{side} px / {area:,} px²"


def render_diff(before, after, markdown):
    before_models = before.get("models", {})
    after_models = after["models"]
    added_names = sorted(set(after_models) - set(before_models))
    removed_names = sorted(set(before_models) - set(after_models))
    changed_rows = [
        (before_models[n], after_models[n])
        for n in sorted(set(before_models) & set(after_models))
        if (before_models[n].get("matched"), before_models[n].get("side"), before_models[n].get("area"))
        != (after_models[n]["matched"], after_models[n]["side"], after_models[n]["area"])
    ]
    added_unmapped = [after_models[n] for n in added_names if after_models[n]["matched"] is None]
    added_mapped = [after_models[n] for n in added_names if after_models[n]["matched"] is not None]
    all_unmapped = sorted(
        (m for m in after_models.values() if m["matched"] is None),
        key=lambda m: (m["release_date"], m["name"]),
        reverse=True,
    )
    defaults = after["defaults"]
    default_desc = fmt_limit(defaults["side"], defaults["area"])

    lines = []
    if markdown:
        lines.append("### Vision (`sight.rs`) report")
        lines.append("")
        lines.append(
            f"- Built-in vision models: **{len(after_models)}** "
            f"(+{len(added_names)} / -{len(removed_names)})"
        )
        lines.append(
            f"- New models using default fallback (`{default_desc}`): "
            f"**{len(added_unmapped)}**"
        )
        lines.append(
            f"- New models matched by existing `FAMILIES` rows: **{len(added_mapped)}**"
        )
        if after["unreached"]:
            rows = ", ".join(f"`{r}`" for r in after["unreached"])
            lines.append(
                f"- **Warning — unreached `FAMILIES` rows** (`sight_tests` will fail): {rows}"
            )
        else:
            lines.append("- Every `FAMILIES` row in `sight.rs` is reached.")

        if added_unmapped:
            lines.extend([
                "",
                "#### New unmapped vision models (default fallback)",
                "",
                "Check vendor vision limits or run the eye-chart probe if these need an explicit row in `packages/providers/models/src/sight.rs`:",
                "",
                "| Model | Family | Released | Providers | Fallback |",
                "|---|---|---|---|---|",
            ])
            for m in sorted(added_unmapped, key=lambda x: (x["release_date"], x["name"]), reverse=True):
                fam = m["family"] or "—"
                rel = m["release_date"] or "—"
                provs = ", ".join(m["providers"])
                lines.append(f"| `{m['name']}` | `{fam}` | {rel} | {provs} | `{default_desc}` |")

        if added_mapped:
            lines.extend([
                "",
                "#### New vision models matched by existing `FAMILIES`",
                "",
                "Double-check vendor docs in case a new generation changed image resolution limits:",
                "",
                "| Model | Matched row | Limit | Released | Providers |",
                "|---|---|---|---|---|",
            ])
            for m in sorted(added_mapped, key=lambda x: (x["release_date"], x["name"]), reverse=True):
                rel = m["release_date"] or "—"
                provs = ", ".join(m["providers"])
                lim = fmt_limit(m["side"], m["area"])
                lines.append(f"| `{m['name']}` | `{m['matched']}` | `{lim}` | {rel} | {provs} |")

        if changed_rows:
            lines.extend([
                "",
                "#### Vision models with changed `sight.rs` limits",
                "",
                "| Model | Before | After |",
                "|---|---|---|",
            ])
            for prev, curr in changed_rows:
                old_row = prev.get("matched") or "default"
                new_row = curr["matched"] or "default"
                old_lim = fmt_limit(prev["side"], prev["area"])
                new_lim = fmt_limit(curr["side"], curr["area"])
                lines.append(
                    f"| `{curr['name']}` | `{old_row}` (`{old_lim}`) | `{new_row}` (`{new_lim}`) |"
                )

        if removed_names:
            lines.extend(["", "#### Removed vision models", ""])
            for name in removed_names:
                prev = before_models[name]
                matched = f"`{prev['matched']}`" if prev.get("matched") else "default"
                lines.append(f"- `{name}` (was {matched})")

        if all_unmapped:
            lines.extend([
                "",
                f"<details><summary>All {len(all_unmapped)} built-in vision models currently on default ({default_desc})</summary>",
                "",
                "| Model | Family | Released | Providers |",
                "|---|---|---|---|",
            ])
            for m in all_unmapped:
                fam = m["family"] or "—"
                rel = m["release_date"] or "—"
                provs = ", ".join(m["providers"])
                lines.append(f"| `{m['name']}` | `{fam}` | {rel} | {provs} |")
            lines.extend(["", "</details>"])
    else:
        lines.append(
            f"Vision models: {len(after_models)} (+{len(added_names)} / -{len(removed_names)})"
        )
        lines.append(f"New unmapped ({default_desc}): {len(added_unmapped)}")
        for m in added_unmapped:
            lines.append(f"  + [default] {m['name']} ({', '.join(m['providers'])})")
        lines.append(f"New mapped: {len(added_mapped)}")
        for m in added_mapped:
            lines.append(
                f"  + [{m['matched']}] {m['name']} -> {fmt_limit(m['side'], m['area'])}"
            )
        if changed_rows:
            lines.append(f"Changed limits: {len(changed_rows)}")
            for prev, curr in changed_rows:
                old_row = prev.get("matched") or "default"
                new_row = curr["matched"] or "default"
                lines.append(f"  ~ {curr['name']}: {old_row} -> {new_row}")
        if removed_names:
            lines.append(f"Removed: {len(removed_names)}")
            for name in removed_names:
                lines.append(f"  - {name}")
        if after["unreached"]:
            lines.append(f"WARNING unreached FAMILIES rows: {', '.join(after['unreached'])}")
    return "\n".join(lines) + "\n"


def render_audit(state, markdown):
    models = state["models"]
    counts = {row["part"]: 0 for row in state["families"]}
    unmapped = []
    for m in models.values():
        if m["matched"] is None:
            unmapped.append(m)
        else:
            counts[m["matched"]] += 1
    unmapped.sort(key=lambda m: (m["release_date"], m["name"]), reverse=True)
    defaults = state["defaults"]
    default_desc = fmt_limit(defaults["side"], defaults["area"])

    lines = []
    if markdown:
        lines.extend([
            "### Vision (`sight.rs`) catalog audit",
            "",
            f"Built-in vision models: **{len(models)}** "
            f"({len(models) - len(unmapped)} matched by `FAMILIES`, "
            f"{len(unmapped)} on default `{default_desc}`).",
            "",
            "| `FAMILIES` row | Limit | Matched models |",
            "|---|---|---|",
        ])
        for row in state["families"]:
            lim = fmt_limit(row["side"], row["area"])
            lines.append(f"| `{row['part']}` | `{lim}` | {counts[row['part']]} |")
        if state["unreached"]:
            rows = ", ".join(f"`{r}`" for r in state["unreached"])
            lines.extend(["", f"**Warning — unreached rows:** {rows}"])
        if unmapped:
            lines.extend([
                "",
                f"#### Unmapped vision models (using default `{default_desc}`)",
                "",
                "| Model | Family | Released | Providers |",
                "|---|---|---|---|",
            ])
            for m in unmapped:
                fam = m["family"] or "—"
                rel = m["release_date"] or "—"
                provs = ", ".join(m["providers"])
                lines.append(f"| `{m['name']}` | `{fam}` | {rel} | {provs} |")
    else:
        lines.append(
            f"Built-in vision models: {len(models)} "
            f"({len(models) - len(unmapped)} matched, {len(unmapped)} on default {default_desc})"
        )
        for row in state["families"]:
            lim = fmt_limit(row["side"], row["area"])
            count = counts[row["part"]]
            noun = "model" if count == 1 else "models"
            lines.append(f"  {row['part']:18s} {lim:22s} ({count} {noun})")
        if state["unreached"]:
            lines.append(f"WARNING unreached FAMILIES rows: {', '.join(state['unreached'])}")
        if unmapped:
            lines.append(f"Unmapped ({len(unmapped)}):")
            for m in unmapped:
                rel = m["release_date"] or "unknown"
                lines.append(f"  {m['name']} ({rel}; {', '.join(m['providers'])})")
    return "\n".join(lines) + "\n"


def parse_args(argv):
    parser = argparse.ArgumentParser(
        prog="scripts/sight_report.py",
        usage=USAGE.removeprefix("usage: "),
        add_help=True,
    )
    parser.add_argument("--snapshot", type=pathlib.Path, help="write JSON snapshot to PATH")
    parser.add_argument("--before", type=pathlib.Path, help="diff against snapshot JSON at PATH")
    parser.add_argument("--markdown", action="store_true", help="format report as Markdown")
    parser.add_argument("--crate", type=pathlib.Path, default=DEFAULT_CRATE,
                        help="path to packages/providers/models")
    try:
        return parser.parse_args(argv)
    except SystemExit as exc:
        if exc.code != 0:
            raise
        sys.exit(0)


def main(argv=None):
    args = parse_args(sys.argv[1:] if argv is None else argv)
    before = None
    if args.before is not None:
        try:
            before = json.loads(args.before.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError) as exc:
            print(f"sight_report: cannot read {args.before}: {exc}", file=sys.stderr)
            print(USAGE, file=sys.stderr)
            sys.exit(2)

    try:
        state = scan_catalog(args.crate)
    except (OSError, ValueError) as exc:
        print(f"sight_report: {exc}", file=sys.stderr)
        print(USAGE, file=sys.stderr)
        sys.exit(2)

    if args.snapshot is not None:
        args.snapshot.parent.mkdir(parents=True, exist_ok=True)
        args.snapshot.write_text(json.dumps(state, indent=2, sort_keys=True) + "\n", encoding="utf-8")
        print(f"wrote {len(state['models'])} vision models to {args.snapshot}", file=sys.stderr)
        if args.before is None and not args.markdown:
            return

    if before is not None:
        sys.stdout.write(render_diff(before, state, args.markdown))
    else:
        sys.stdout.write(render_audit(state, args.markdown))


if __name__ == "__main__":
    main()

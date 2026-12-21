"""Offline ChannelTabs UI review. Requires Playwright and Chromium, no Discord session."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[1]
# Detect actual clipped glyph runs as well as ellipses introduced by our Rust measurer.
CHECK = """() => {
 const issues=[];
 for (const el of document.querySelectorAll("section > div")) {
   const b=el.getBoundingClientRect();
   if (b.left < -1 || b.right > innerWidth+1 || b.top < -1 || b.bottom > innerHeight+1)
     issues.push(['outside',el.innerText.slice(0,30)]);
 }
 for (const el of document.querySelectorAll("span")) {
   const b=el.getBoundingClientRect(), label=el.textContent;
   if (label.endsWith("…")) issues.push(['ellipsis',label]);
   for(let p=el.parentElement;p;p=p.parentElement){
     if(getComputedStyle(p).overflow!=="hidden") continue;
     const r=p.getBoundingClientRect();
     if(b.left<r.left-1 || b.right>r.right+1 || b.top<r.top-1 || b.bottom>r.bottom+1){
        issues.push(['clip',label]);break;
     }
   }
 }
 return issues;
}"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--reuse", action="store_true", help="render existing HTML captures")
    parser.add_argument("--strict", action="store_true", help="fail on clipping, offscreen roots or changed references")
    parser.add_argument("--compare", type=Path, help="compare rendered frames with reference PNGs")
    args = parser.parse_args()
    if args.compare and args.compare.resolve() == args.output.resolve():
        parser.error("reference directory must differ from output")
    folder = args.output.resolve()
    folder.mkdir(parents=True, exist_ok=True)
    if not args.reuse:
        subprocess.run(["cargo", "test", "--locked", "-p", "phoecord-loader", "--lib",
                        "export_channel_tabs", "--", "--ignored"], check=True, cwd=ROOT,
                       env=dict(os.environ, CHANNEL_TABS_VISUAL=str(folder)))
    report = {}
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=shutil.which("chromium"))
        for scale in (1, 1.5):
            page = browser.new_page(device_scale_factor=scale, offline=True)
            for path in sorted(folder.glob("*.html")):
                _, _, width, height = path.stem.split("-")
                page.set_viewport_size({"width": int(width), "height": int(height)})
                page.set_content(path.read_text(encoding="utf-8"))
                page.evaluate("document.fonts.ready")
                name = f"{path.stem}-{int(scale*100)}"
                issues = page.evaluate(CHECK)
                # Full command names are expected in these fixtures. Channel
                # labels carry a # and the overflow row is a single ellipsis.
                report[name] = [
                    ["shortened command" if kind == "ellipsis" and value != "…"
                     and "#" not in value else kind, value]
                    for kind, value in issues
                ]
                page.screenshot(path=str(folder / f"{name}.png"))
            page.close()
        browser.close()
    if args.compare:
        from PIL import Image, ImageChops
        refs = list(args.compare.glob("*.png"))
        if not refs:
            parser.error("no reference PNGs found")
        for ref in refs:
            if ref.stem not in report:
                report[ref.stem] = [["missing", ref.name]]
                continue
            with Image.open(ref) as a, Image.open(folder / ref.name) as b:
                if a.size != b.size:
                    report[ref.stem].append(["resized", ref.name])
                    continue
                delta = ImageChops.difference(a.convert("RGB"), b.convert("RGB"))
                if delta.getbbox():
                    report[ref.stem].append(["changed", delta.getbbox()])
                    (folder / "diff").mkdir(exist_ok=True)
                    delta.save(folder / "diff" / ref.name)
    (folder / "report.json").write_text(json.dumps(report, ensure_ascii=False, indent=2))
    errors = sum(k != "ellipsis" for issues in report.values() for k, _ in issues)
    print(f"{len(report)} frames, {errors} geometry or reference warnings")
    if not report or (args.strict and errors):
        raise SystemExit(1)


if __name__ == "__main__":
    main()

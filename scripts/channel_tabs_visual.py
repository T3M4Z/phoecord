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
    parser.add_argument("--strict", action="store_true", help="fail on clipping or offscreen roots")
    args = parser.parse_args()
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
                report[name] = page.evaluate(CHECK)
                page.screenshot(path=str(folder / f"{name}.png"))
            page.close()
        browser.close()
    (folder / "report.json").write_text(json.dumps(report, ensure_ascii=False, indent=2))
    errors = sum(k != "ellipsis" for issues in report.values() for k, _ in issues)
    print(f"{len(report)} frames, {errors} geometry warnings")
    if not report or (args.strict and errors):
        raise SystemExit(1)


if __name__ == "__main__":
    main()

"""Rebuild the white Lucide UI atlas from the existing licensed vector assets."""
from pathlib import Path
import json
import subprocess
base=Path(__file__).resolve().parent
source=base.parents[1]/"tools/studio"
icons=json.loads((source/"icons.json").read_text())
names="file-plus-2 folder-open save undo-2 redo-2 search settings circle-help chevron-down chevron-right chevron-up x check circle-check circle-alert triangle-alert info folder-tree folder-root folder-open folder box layers layers-2 magnet cylinder circuit-board database activity chart-line chart-column grid-3x3 sliders-horizontal square-terminal logs play file-down download table-2 split panel-left panel-bottom panel-right type focus zoom-in zoom-out eye eye-off ruler vector-square waypoints cpu workflow layout-panel-left panels-top-left keyboard book-open history list-checks refresh-cw plus minus rotate-3d grip-vertical chevron-left square-dashed arrow-up-right command badge-check zap".split()
names=list(dict.fromkeys(names))
rows=(len(names)+9)//10
atlas=['<svg xmlns="http://www.w3.org/2000/svg" width="480" height="'+str(rows*48)+'" fill="none" stroke="white" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">']
for i,name in enumerate(names):
    atlas.append(f'<g transform="translate({i%10*48},{i//10*48}) scale(2)">{icons[name]}</g>')
atlas.append('</svg>')
subprocess.run(['rsvg-convert','-o',str(base/'icons.png')],input=''.join(atlas).encode(),check=True)
(base/'icons.txt').write_text(' '.join(names))
subprocess.run(['rsvg-convert','-w','512','-h','512','-o',str(base/'brand.png'),str(base/'brand.svg')],check=True)
(base/'LICENSE-lucide').write_bytes((source/'LICENSE-lucide').read_bytes())

import collections
import re
import sys

PHASES = [
    ("rows rebuilt (unroot/root)", ("gtk_list_view_update_factories_with", "gtk_list_view_unroot", "gtk_grid_view_root")),
    ("css restyle", ("gtk_css_node_validate",)),
    ("measure", ("gtk_window_measure", "gtk_widget_measure")),
    ("allocate", ("gtk_widget_allocate",)),
    ("snapshot/render", ("gtk_widget_snapshot", "gsk_renderer_render", "gtk_widget_render")),
    ("rpc/json", ("serde_json", "applemusicd_client")),
    ("row bind", ("connect_bind", "factory_bind")),
]
OWN = ("gtk_", "adw_", "gsk_", "pango_", "applemusic", "<applemusic", "applemusicd")


def stacks(path):
    for block in open(path).read().split("\n\n"):
        lines = block.strip().split("\n")[1:]
        frames = [re.sub(r"\+0x.*", "", l.split()[1]) for l in lines if len(l.split()) > 1]
        if frames:
            yield frames


def main():
    path = sys.argv[1]
    top = int(sys.argv[2]) if len(sys.argv) > 2 else 40
    freq = int(sys.argv[3]) if len(sys.argv) > 3 else 4000
    inclusive = collections.Counter()
    phases = collections.Counter()
    total = 0
    for frames in stacks(path):
        total += 1
        for f in set(frames):
            if f.startswith(OWN):
                inclusive[f] += 1
        for name, keys in PHASES:
            if any(k in f for f in frames for k in keys):
                phases[name] += 1
                break
        else:
            phases["other"] += 1
    if not total:
        print("no samples")
        return
    print(f"{total} samples, {total / freq:.2f} s on CPU")
    print("\nphase (first match wins):")
    for name, n in phases.most_common():
        print(f"  {100 * n / total:5.1f}%  {name}")
    print("\ninclusive:")
    for f, n in inclusive.most_common(top):
        print(f"  {100 * n / total:5.1f}%  {f[:110]}")


main()

"""Pakiet reguł YouTube dla aplikacji (src-tauri/src/rules.rs): klienci z yt-dlp master i ostatnie wydanie ejs.

Użycie: youtube-rules.py wynik.json [obecny.json]; bez zmian względem obecnego nic nie zapisuje.
"""
import ast
import datetime
import hashlib
import json
import os
import sys
import urllib.request

BASE = 'https://raw.githubusercontent.com/yt-dlp/yt-dlp/master/yt_dlp/extractor/youtube/_base.py'
EJS = 'https://api.github.com/repos/yt-dlp/ejs/releases/latest'
# nazwa w yt-dlp → klient z player.rs; web_safari to też WEB, więc nazwy klienta z tabeli nie wystarczą
CLIENTS = {
    'visionos': 'VISIONOS',
    'tv_samsung': 'TVHTML5',
    'web_embedded': 'WEB_EMBEDDED_PLAYER',
    'web': 'WEB',
    'mweb': 'MWEB',
    'web_music': 'WEB_REMIX',
    'web_creator': 'WEB_CREATOR',
}


def get(url):
    headers = {'User-Agent': 'zenith-rules'}
    token = os.environ.get('GH_TOKEN')
    if token and url.startswith('https://api.github.com/'):
        headers['Authorization'] = f'Bearer {token}'
    with urllib.request.urlopen(urllib.request.Request(url, headers=headers), timeout=30) as r:
        return r.read()


def clients(source):
    """Tabela jest czytana jako dane: kod z yt-dlp nigdy się tu nie wykonuje."""
    table = next(
        n.value for n in ast.parse(source).body
        if isinstance(n, ast.Assign) and getattr(n.targets[0], 'id', '') == 'INNERTUBE_CLIENTS'
    )
    rows = {k.value: v for k, v in zip(table.keys, table.values)}

    def field(row, name):
        return next(v for k, v in zip(row.keys, row.values) if k.value == name)

    out = {}
    for name, ours in CLIENTS.items():
        c = ast.literal_eval(field(field(rows[name], 'INNERTUBE_CONTEXT'), 'client'))
        assert c.pop('clientName') == ours, name
        out[ours] = {'version': c.pop('clientVersion')}
        ua = c.pop('userAgent', None)
        if ua:
            out[ours]['user_agent'] = ua
        if c:
            out[ours]['extra'] = c
    return out


def solver():
    files = {a['name']: a for a in json.loads(get(EJS))['assets']}

    def text(name):
        body = get(files[name]['browser_download_url'])
        assert files[name]['digest'] == 'sha256:' + hashlib.sha256(body).hexdigest(), name
        return body.decode()

    return {'lib': text('yt.solver.lib.min.js'), 'core': text('yt.solver.core.min.js')}


def main():
    out, old = sys.argv[1], sys.argv[2] if len(sys.argv) > 2 else ''
    rules = {'clients': clients(get(BASE).decode()), 'solver': solver()}
    if old and os.path.exists(old):
        with open(old, encoding='utf-8') as f:
            was = json.load(f)
        if {k: was.get(k) for k in rules} == rules:
            return print('no changes')
    now = datetime.datetime.now(datetime.timezone.utc)
    with open(out, 'w', encoding='utf-8', newline='\n') as f:
        json.dump({'rev': int(now.strftime('%Y%m%d%H')), **rules}, f)
    print(json.dumps(rules['clients'], indent=1))


main()

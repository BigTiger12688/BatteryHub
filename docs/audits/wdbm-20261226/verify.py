"""Rebuild the dated WDBM audit offline. Run from BatteryHub, see README.md.

Device identifiers and protocol metadata: krisgfx9 and WDBM contributors,
GPL-3.0-or-later. References and revision links are in the accompanying report.
"""
import argparse
import csv
import hashlib
import json
import os
import re
import subprocess
import tempfile
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
TIP = 'c46ba83205b33097d26b7e22fb43f7fad679c5ec'
FIRST = 'bfb0acf6a4c7f3deb2e16ccaf1d30e4018f66c25'
SECOND = '54ae43427ca23a9fb7793de25684adc0e9c7ea2f'
LIB_SHA = '8fd98cfe7afdbfa1dbf7f1f0cbdd6b4e4ef70b14b818cc14e4522c10a1431239'


def show(repo, rev, filename):
    return subprocess.check_output(['git', '-C', repo, 'show', rev + ':' + filename],
                                   encoding='utf-8')


def devices(text, first_line=1):
    """Only Devices cells. The How column also contains a reference PID."""
    active = False
    result = {}
    for n, line in enumerate(text.splitlines(), first_line):
        if line.startswith('**Added from device requests:'):
            active = True
        if line.startswith('**Tested on real hardware:') and active:
            break
        if active and line.startswith('| **'):
            _, group, items, *_ = line.split('|')
            for key in re.findall(r'\b[0-9A-F]{4}:[0-9A-F]{4}\b', items):
                assert key not in result, key
                result[key] = n, group.strip(' *')
    return result


def model_hints(lines, table):
    # Short labels for filtering. Keep unlabelled PIDs unlabelled when the
    # upstream group is ambiguous (notably "More 2.4 GHz mice").
    hints = {}
    for n in sorted({n for n, group in table.values()}):
        items = re.sub(r'\([^)]*\)', '', lines[n - 1].split('|')[2])
        parts = re.split(r'`([0-9A-F]{4}:[0-9A-F]{4})`', items)
        previous = ''
        for fragment, key in zip(parts[::2], parts[1::2]):
            label = re.split('[:;,]', fragment)[-1].strip().removesuffix(' on')
            if label in ('/ cable', 'and cable'):
                label = previous.removesuffix(' receiver') + ' USB'
            elif label in ('', 'and'):
                label = previous
            hints[key] = previous = label.removeprefix('and ')
    hints.update({'1532:101E': 'BlackShark V3 PS', '1532:1021': 'BlackShark V3 X PS',
                  '3654:5055': 'ZG4 / G3', '36A7:A887': '', '3662:0002': '',
                  '24AE:1856': 'Rapoo', '24AE:1869': 'Rapoo', '1956:3001': '',
                  '38EE:000D': 'Akko', '1EA7:CED3': 'Zoom75 Wireless'})
    assert hints.keys() == table.keys()
    return hints


def library(release):
    rules = {}
    for path in sorted((ROOT / 'device-library/rules').glob('*.json')):
        data = json.loads(path.read_text(encoding='utf-8'))
        key = data.get('product') or data['id']
        assert key not in rules and path.stem == key.replace(':', '-').replace('*', 'any')
        rules[key] = data
    if release:
        blob = release.read_bytes()
        assert hashlib.sha256(blob).hexdigest() == LIB_SHA
        feed = json.loads(blob)
        assert feed['version'] == 8 and len(feed['rules']) == len(rules)
        assert {x.get('product') or x['id']: x for x in feed['rules']} == rules
    return rules


# One synthetic example per kKnown family. From Matches() in known_receivers.cpp.
# Fields: page, usage, input, output, feature, interface. Unspecified feature
# sizes are zero, unspecified interfaces are 1. NearLink also accepts output 256.
SAMPLES = {
    'Compx': (0xff02, 2, 17, 17, 0, 1),
    'Bitmouse': (0xff05, 1, 64, 64, 0, 1),
    'Holtek': (0xff10, 1, 65, 65, 9, 1),
    'DriverCore': (0xffff, 0, 0, 0, 65, 1),
    'Launcher': (0xff0a, 1, 65, 65, 0, 1),
    'Icarus': (0xffb2, 1, 64, 64, 0, 1),
    'Raigor': (0xffb5, 1, 8, 8, 0, 1),
    'Telink': (0x008c, 1, 33, 33, 1001, 1),
    'Sinowealth': (0xff00, 1, 0, 0, 8, 1),
    'Feature09': (0xff02, 2, 8, 0, 520, 1),
    'Semico': (0xff02, 2, 65, 65, 0, 0),
    'Blk': (0xff90, 1, 64, 64, 0, 1),
    'NearLink': (0xffa0, 2, 64, 64, 0, 1),
    'Hecate': (0xff02, 2, 64, 64, 0, 1),
    'Yjx': (0xff01, 16, 65, 65, 0, 1),
    'Evision': (0xff1c, 0x92, 64, 64, 0, 1),
}
SAMPLES.update(SemicoMouse=SAMPLES['Semico'], Xiberia=SAMPLES['Blk'],
               EvisionMouse=SAMPLES['Evision'], Iqunix=SAMPLES['Evision'])
SAMPLES.update(SONiX=(0xff60, 0x61, 33, 33, 0, 2), BY=(0xff02, 2, 20, 20, 0, 1))


def classify(exe, folder, key, family):
    page, usage, i, o, f, iface = SAMPLES[family]
    if family == 'SONiX' and key.startswith('0C45:'):
        iface = 3
        if key in ('0C45:FEF9', '0C45:FEFA'):
            i = o = 65
    vid, pid = (int(part, 16) for part in key.split(':'))
    layouts = [dict(page=page, usage=usage, sizes=[i, o, f], iface=iface)]
    label = f'{page:04X}:{usage:04X} {i}/{o}/{f} MI{iface}'
    if family in ('SONiX', 'BY'):
        layouts.append(dict(page=1, usage=6, sizes=[9, 2, 0], iface=0))
        label += ' + Keyboard'
    sample = json.dumps(dict(vid=vid, pid=pid, layouts=layouts))
    response = subprocess.check_output([exe], input=sample, encoding='utf-8',
                                       env=dict(os.environ, LOCALAPPDATA=folder))
    r = json.loads(response)
    return label, r['status'], ' '.join(r['drivers'])


# Driver assignments for the other request-table entries, keyed by the pinned
# README row. For mixed rows list the drivers in Devices-column order, after
# omitting the kKnown rows. Names are checked against production PID literals.
DIRECT = {
    319: ['pressplay_icarus'] * 6 + ['sonix'], 320: 'audeze',
    321: ['misc_mice', 'misc_mice', 'sonix'], 322: 'cherry', 323: 'corsair',
    325: 'darmoshark', 327: 'endorfy', 329: 'misc_mice', 332: 'misc_mice',
    333: ['mchose', 'mchose_modern', 'aula', 'aula'], 334: 'hecate_mojhon',
    335: 'ninjutso', 337: 'rapoo', 338: 'razer_headset', 339: 'aula',
    340: 'sonix', 341: ['roccat'] + ['turtlebeach'] * 9, 342: 'wlmouse',
    345: 'sonix', 348: 'rapoo', 350: 'gamebooster', 351: 'zhuaudio',
    355: 'atk_serial', 356: 'razer_headset', 357: 'hyperx', 359: 'eweadn',
    360: 'rapoo', 361: ['vgn_table.inc'] * 3 + ['mchose_keyboard'] * 3,
    362: ['vaxee', 'misc_mice', 'misc_mice'],
    363: ['dareu'] * 11 + ['rapoo'] * 4 + ['pulsar'] + ['scyrox'] * 3,
    364: ['mchose_headset', 'mchose_modern'] + ['mchose'] * 4,
    365: ['rongyuan', 'aula', 'aula', 'aula', 'logitech'],
    366: ['logitech'] * 2 + ['steelseries'] * 3 + ['rongyuan'],
    367: ['gamesir'] * 3 + ['hecate_mojhon'] * 3, 368: 'sony_pulse3d',
}

# Additional USB bindings identified in first-parent diffs, excluding the
# already listed Nari Essential. Neither slot codes nor BLE model IDs go here.
OTHER = [
    ('#4765', 'atk_bitmouse', 'VXE R1 SE Plus 1K', '373B:133F'),
    ('#5030', 'mchose', 'MCHOSE A5 V2 Ultra USB', '41E4:1101'),
    ('#4823', 'misc_mice', 'Attack Shark G3 Pro USB', '1D57:212C'),
    ('#5003', 'nuphy', 'NuPhy WH80', '19F5:8F01'),
    ('#5013', 'pwnage', 'Pwnage Symm 3', '3662:2012'),
    ('#5070', 'ikf', 'iKF', '38B1:3411 38B1:3412 38B1:3418 38B1:3419 38B1:341A'),
    ('#4995', 'akko_keyboard', 'Akko 2.4G', '25A7:2420'),
    ('#4689', 'gamebooster', 'GAMEBOOSTER GB-WM18W', '36A4:4001 36A4:4000 B6A4:4001 B6A4:4000'),
    ('#4721', 'xiaomi', 'Xiaomi Mi Mouse 4 Pro', '2717:50FC'),
    ('#4726', 'scuf', 'SCUF Nemesis Pro', '1B1C:3A41 1B1C:3A42 1B1C:3A3F 1B1C:3A40'),
    ('#4724', 'hecate_g5m_pro', 'HECATE G5M Pro Dual 8K', '35BB:D3F8 35BB:D3F9'),
    ('#4697', 'beitong', 'BEITONG KP40B', '20BC:5146 20BC:5145 20DD:5146 20DD:5145'),
    ('2f24c71', 'steelseries', 'Arctis Nova 5X', '1038:2255'),
    ('2ce9044', 'ninjutso', 'Ninjutso Sora V3', '093A:EB02 093A:E010'),
    ('2ce9044', 'alienware', 'Alienware Pro', '413C:A529'),
]

NOTES = {
    '0BDA:4762': 'G3 Mouse 未通过 A5 Ultra 的名称白名单',
    '1915:0723': '仅接受 8C，缺 M3 Pro Max 的 8E 回复',
    '24AE:1214': '13/16/19 字节入口未放行 7 字节 BB B0',
    '24AE:1423': '16/19 字节入口未放行 13 字节',
    '24AE:4616': '16/19 字节入口未放行 13 字节',
    '363C:ED00': '本地 AJ 128 字节，缺 NearLink 分支',
    '3770:0300': '本地 DriverCore，缺 17 字节 Compx 分支',
    '373B:133F': '同类 BitMouse 查询，本地限定 64/64 字节',
    '320F:5048': 'IQUNIX 不回显序号，不能沿用通用 EVision 充电位',
    '320F:22BA': 'AULA X9 另有按产品名分流，勿按 EVision 键盘发送',
    '258A:0138': 'd5787c3 改为 Feature 09，仅有 100% 样本',
    '3654:5055': '上游由抓包解出 20%，无充电位',
    'B832:0011': '机主提供帧，读数精度待核实',
    '1B1C:3A42': '仅识别未配对接收器，不读取电量',
    '379A:3904': '上游测试允许第六字节为零，本地通用 Compx 拒绝',
    '35BB:D3F8': 'USB 充电状态可能没有百分比',
    '35BB:D3F9': '重连首帧 100% 需复查',
}
CONFIRMED = set('248D:5B5F 0C45:FEF9 046A:01E4 1915:0723 3738:00AE 320F:5048 '
                '379A:3904 17EF:61AF 0BDA:4762 413D:2104 24AE:1205 10F5:5017 10F5:2232'.split())


def collect(repo):
    text = show(repo, TIP, 'README.md')
    table = devices(text)
    hints = model_hints(text.splitlines(), table)
    first = devices(show(repo, FIRST, 'README.md')).keys()
    prior = devices(show(repo, SECOND + '^', 'README.md')).keys()
    second = devices(show(repo, SECOND, 'README.md')).keys() - prior
    assert not devices(show(repo, FIRST + '^', 'README.md'))
    assert len(first) == 347 and len(second) == 109 and not first & second
    assert prior - first == {'1532:051E'} and prior | second == table.keys()
    assert '35BB:A00B' not in table and len(table) == 457

    known = {}
    source = show(repo, TIP, 'src/drivers/known_receivers.cpp')
    for v, p, f, tail in re.findall(r'\{ 0x(\w{4}), 0x(\w{4}), Family::(\w+), ([^\n]+)', source):
        key = v + ':' + p
        assert key not in known and key in table and f in SAMPLES
        known[key] = f, ', true }' in tail
    assert len(known) == 241

    assignments = {}
    index = Counter()
    for key, (n, group) in table.items():
        pr = '#5153' if key in first else '#5163' if key in second else '#5162'
        if key in known:
            driver = 'known_receivers'
        else:
            entry = DIRECT[n]
            driver = entry if isinstance(entry, str) else entry[index[n]]
            index[n] += 1
        assignments[key] = pr, group, driver, n
    for pr, driver, group, keys in OTHER:
        for key in keys.split():
            assert key not in assignments
            assignments[key] = pr, group, driver, ''
    assert len(assignments) == 487

    sources = {}
    for key, (_, _, driver, _) in assignments.items():
        file = driver if '.' in driver else driver + '.cpp'
        if file not in sources:
            sources[file] = show(repo, TIP, 'src/drivers/' + file)
        vid, pid = key.split(':')
        assert re.search(r'0x(?:' + vid + ')?' + pid + r'\b', sources[file], re.I), (key, file)
    return assignments, known, hints


def check_bindings(rules, assignments, known):
    # Validate the static comparisons that the request classifier cannot make.
    for rule in rules.values():
        for flow in rule['config'].get('flows', []):
            pair = flow.get('system', {}).get('product')
            if pair:
                assert '%04X:%04X' % tuple(pair) not in assignments
    matches = {k for k in known if k in rules and k.startswith('373B:')}
    assert len(matches) == 14 and sum(known[k][1] for k in matches) == 9
    for key in matches:
        family = known[key][0]
        page, usage, i, o, feat, _ = SAMPLES[family]
        flow, = rules[key]['config']['flows']
        assert flow['page'] == page and flow['usages'] == [usage] and not flow.get('wired')
        assert flow['sizes'] == [[0, i, i], [1, o, o]] + ([[2, feat, feat]] if feat else [])
        requests = [s['request'] for s in flow['steps']]
        if family == 'Bitmouse':
            assert [q[6] for q in requests] == [7, 15] and flow['fields'][0]['from'] == [0, 7]
        else:
            assert family == 'Holtek' and requests[0][:2] == [0, 0x82]
            assert flow['fields'][0]['from'] == [0, 8] and flow['fields'][0]['mask'] == 127
    for pid, size in [('1214', 7), ('1423', 13), ('4616', 13)]:
        lengths = rules['24AE:' + pid]['config']['notification']['lengths']
        assert all(not lo <= size <= hi for lo, hi in lengths)
    assert [0, 2, 140, 140, 255] in rules['1915:0723']['config']['flows'][0]['steps'][0]['accept']
    aliases = rules['0BDA:4762']['config']['flows'][0]['aliases']
    assert aliases and 'g3 mouse' not in {name.lower() for name, _ in aliases}
    assert rules['363C:ED00']['config']['endpoints'][0]['sizes'] == [[0, 128, 128], [1, 128, 128]]
    assert rules['3770:0300']['config']['reports'] == ['Core']
    routes = rules['auto:mouse-3770']['config']['wireless']['routes']
    assert any(r['report'] == 'Compx' and 0x300 in r['exclude'] for r in routes)
    logi = rules['046D:*']['config']['radio']['endpoints']
    assert not any([0xff43, u] in e['usages'] for e in logi for u in (0x301, 0x302))


def audit(args):
    rules = library(args.release)
    assignments, known, hints = collect(args.upstream)
    check_bindings(rules, assignments, known)
    samples = {key: family for key, (family, _) in known.items()}
    keyboards = {k: 'SONiX' if a[2] == 'sonix' else 'BY'
                 for k, a in assignments.items() if a[2] in ('sonix', 'aula')}
    assert len(keyboards) == 45 and not keyboards.keys() & samples.keys()
    samples.update(keyboards)
    with tempfile.TemporaryDirectory() as folder, ThreadPoolExecutor(max_workers=4) as pool:
        tasks = {k: pool.submit(classify, args.classifier, folder, k, family)
                 for k, family in samples.items()}
        results = {k: t.result() for k, t in tasks.items()}

    rows = []
    exact = Counter()
    for key, (pr, group, driver, line) in assignments.items():
        family, cable = known.get(key, ('', False))
        sample, status, candidates = results.get(key, ('', '', ''))
        rule = rules.get(key)
        note = NOTES.get(key, '')
        if key.startswith('046D:'):
            note = '有 046D:*，但通配端点未列 FF43:0301/0302'
        if family == 'EvisionMouse' and not note:
            note = '鼠标查询参数为 02，通用键盘参数为 00'
        if key in ('258A:002E', '258A:009A'):
            note = '258A 的 Core 分组可先拦截通用探测'
        if family == 'Launcher':
            note = '通用模板仅接收 8C，上游也接收 8E'
        if family == 'Xiberia':
            note = '通用模板缺少 BLK 回退'
        if family == 'SemicoMouse':
            note = '同一查询可能归为键盘'
        if key.startswith('3206:'):
            note = '另需 COM 口，不按 HID 判断'
        if rule and key.startswith('373B:') and key in known:
            note = '协议相近，未标 USB 线缆' if cable else '查询与集合基本对应'
        if rule:
            exact[pr] += 1
        label = '两批申请' if pr in ('#5153', '#5163') else '表内单独追加' if line else '表外补充'
        file = driver if '.' in driver else driver + '.cpp'
        rows.append([label, pr, key, group, line, hints.get(key, ''), file, family,
                     '是' if key in CONFIRMED else '', '有' if rule else '无',
                     rule['name'] if rule else '', sample, status, candidates, note])
    assert sum(exact.values()) == 22 and exact['#5153'] == 16 and exact['#5163'] == 5
    assert sum(1 for key in CONFIRMED if key in rules) == 2
    rows.sort(key=lambda row: (row[0] != '两批申请', row[0] == '表外补充',
                               row[1], row[4], row[2]))
    with args.output.open('w', encoding='utf-8-sig', newline='') as dest:
        writer = csv.writer(dest, lineterminator='\n')
        writer.writerow(['范围', '上游PR或提交', 'VID:PID', '设备组', '上游README行', '型号线索', '上游驱动',
                         'kKnown协议', '申请表标注确认', '精确规则', '本地规则名', '合成接口样例',
                         '离线分类', '候选模板', '复核备注'])
        writer.writerows(rows)
    print('Exact', dict(exact), 'of', len(rows))
    print('kKnown', Counter(results[k][1] for k in known))
    print('Keyboard', Counter((f, results[k][1]) for k, f in keyboards.items()))


if __name__ == '__main__':
    if not __debug__:
        raise SystemExit('Please run without -O to enable the audit checks.')
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('upstream', type=Path)
    parser.add_argument('--release', type=Path)
    parser.add_argument('--classifier', type=Path, default=ROOT / 'target/debug/examples/device_request.exe')
    parser.add_argument('--output', type=Path, default=ROOT / 'target/wdbm-devices.csv')
    audit(parser.parse_args())

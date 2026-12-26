# -*- coding: utf-8 -*-
# OrangeFox v5：修复主题字体变量导致的字体加载失败
# 1) theme_font/theme_sec_font 变量 → NotoSansSC
# 2) font.xml 全部 filename → NotoSansSC-Regular.ttf
# 3) 提供 NotoSansSC-Regular.ttf + NotoSansSC-Medium.ttf（符号链接）
# 4) 删除其他全部拉丁字体
# 5) 完整 zh_CN（1106 条）
import gzip, sys, re, hashlib
sys.path.insert(0, r'E:/tmp')
import newc_tool as N

BASE = r'E:/tmp/of_fu3/ramdisk.cpio'
OUT  = r'F:/Projects/VIrigin/out/fixed'
FONT = r'F:/Projects/VIrigin/out/work/fonts/NotoSansSC-subset.ttf'
ZH   = r'F:/Projects/VIrigin/out/work/zh_CN_complete.xml'

def sha(b): return hashlib.sha256(b).hexdigest()

es = N.read_newc(open(BASE, 'rb').read())
print('base entries', len(es))

# 1) 完整 zh_CN
zh_cn = open(ZH, 'rb').read()
N.set_entry(es, 'twres/languages/zh_CN.xml', zh_cn, mode=0o100644, mtime=0)

# 2) font.xml：变量 + filename 全部指向 NotoSansSC
font_e = N.get_entry(es, 'twres/themes/font.xml')
font_xml = font_e['body'].decode('utf-8')
font_xml = font_xml.replace(
    '<variable name="theme_font" value="InterDisplay"/>',
    '<variable name="theme_font" value="NotoSansSC"/>')
font_xml = font_xml.replace(
    '<variable name="theme_sec_font" value="InterDisplay"/>',
    '<variable name="theme_sec_font" value="NotoSansSC"/>')
font_xml = re.sub(r'filename="[A-Za-z0-9_.-]+\.ttf"', 'filename="NotoSansSC-Regular.ttf"', font_xml)
assert 'value="NotoSansSC"' in font_xml and 'InterDisplay' not in font_xml
font_e['body'] = font_xml.encode('utf-8')
print('font.xml variables + filenames -> NotoSansSC')

# 3) CJK 字体：Regular 真身 + Medium 符号链接；删除其他全部字体
font_sub = open(FONT, 'rb').read()
N.set_entry(es, 'twres/fonts/NotoSansSC-Regular.ttf', font_sub, mode=0o100644, mtime=0)
N.set_entry(es, 'twres/fonts/NotoSansSC-Medium.ttf',
            b'twres/fonts/NotoSansSC-Regular.ttf', mode=0o120777, mtime=0)
removed = []
for e in list(es):
    n = e['name']
    if n.startswith('twres/fonts/') and n not in (
        'twres/fonts/NotoSansSC-Regular.ttf', 'twres/fonts/NotoSansSC-Medium.ttf'):
        removed.append((n, e.get('filesize', 0)))
        es.remove(e)
print('removed fonts:', len(removed), 'raw bytes:', sum(s for _, s in removed))

# 4) 更新 ramdisk-files.sha256sum
sum_e = N.get_entry(es, 'ramdisk-files.sha256sum')
if sum_e is not None:
    lines = sum_e['body'].decode('utf-8', 'replace').splitlines()
    kv, order = {}, []
    for ln in lines:
        if '  ' in ln:
            h, n = ln.split('  ', 1); kv[n.strip()] = h.strip(); order.append(n.strip())
    def upd(name, body):
        key = './' + name
        kv[key] = sha(body)
        if key not in order: order.append(key)
    def rm(name):
        kv.pop('./' + name, None)
    upd('twres/languages/zh_CN.xml', zh_cn)
    upd('twres/fonts/NotoSansSC-Regular.ttf', font_sub)
    upd('twres/themes/font.xml', font_e['body'])
    rm('twres/fonts/NotoSansSC-Medium.ttf')  # 符号链接不入校验表
    for n, _ in removed: rm(n)
    order = [k for k in order if k in kv]
    N.set_entry(es, 'ramdisk-files.sha256sum', '\n'.join('%s  %s' % (kv[k], k) for k in order).encode(), mode=0o100644, mtime=0)
    print('sha256sum updated:', len(order))

new_cpio = N.write_newc(es)
gzc = gzip.compress(new_cpio, 9, mtime=0)
open(OUT + '/TB330FU_orangefox_v5_zhCN.img_tmp', 'wb').write(gzc)
print('v5 ramdisk.gz', len(gzc), 'sha', sha(gzc)[:16])
print('预计 boot: kernel_gz 10859851 + dtb 118073 + ramdisk', len(gzc), '=', 10859851 + 118073 + len(gzc) + 1700, '/ 33554432')

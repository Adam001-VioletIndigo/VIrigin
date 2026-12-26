# -*- coding: utf-8 -*-
# OrangeFox v6：所有被引用的字体文件名 → 符号链接到 NotoSansSC-Regular.ttf（CJK）
# font.xml 保持原样（theme_font=InterDisplay 等变量不动）
import gzip, sys, hashlib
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

# 2) CJK 字体真身 + 全部其他字体文件名改为符号链接
font_sub = open(FONT, 'rb').read()
N.set_entry(es, 'twres/fonts/NotoSansSC-Regular.ttf', font_sub, mode=0o100644, mtime=0)
target = b'NotoSansSC-Regular.ttf'
removed, linked = [], []
for e in list(es):
    n = e['name']
    if n.startswith('twres/fonts/') and n != 'twres/fonts/NotoSansSC-Regular.ttf':
        removed.append((n, e.get('filesize', 0)))
        es.remove(e)
        # 以符号链接重建（保持原文件名）
        es.append(dict(name=n, mode=0o120777, uid=0, gid=0, nlink=1, mtime=0,
                       filesize=len(target), rdevmaj=0, rdevmin=0, body=target))
        linked.append(n)
print('linked fonts:', len(linked), '| removed raw bytes:', sum(s for _, s in removed))

# 3) 更新 ramdisk-files.sha256sum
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
    for n, _ in removed: rm(n)
    order = [k for k in order if k in kv]
    N.set_entry(es, 'ramdisk-files.sha256sum', '\n'.join('%s  %s' % (kv[k], k) for k in order).encode(), mode=0o100644, mtime=0)
    print('sha256sum updated:', len(order))

new_cpio = N.write_newc(es)
gzc = gzip.compress(new_cpio, 9, mtime=0)
open(OUT + '/TB330FU_orangefox_v6_zhCN.img', 'wb').write(gzc)
print('v6 ramdisk.gz', len(gzc), 'sha', sha(gzc)[:16])
print('预计 boot: kernel_gz 10859851 + dtb 118073 + ramdisk', len(gzc), '=', 10859851 + 118073 + len(gzc) + 1700, '/ 33554432')

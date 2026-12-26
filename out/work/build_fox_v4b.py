# -*- coding: utf-8 -*-
# v4b：以 diag4 打包后的 ramdisk（已裁剪+已有修改）为基底
# 更新：完整 zh_CN（1106 条）+ font.xml 指向 CJK 字体 + 新增 CJK 字体文件
import gzip, sys, re
sys.path.insert(0, r'E:/tmp')
import newc_tool as N

raw = gzip.decompress(open('v4_unpacked/ramdisk','rb').read())
es = N.read_newc(raw)
print('base entries', len(es))

# 1) 完整 zh_CN（1106 条）
zh_cn = open('zh_CN_complete.xml','rb').read()
N.set_entry(es, 'twres/languages/zh_CN.xml', zh_cn, mode=0o100644, mtime=0)

# 2) font.xml 全部指向 CJK 字体
font_e = N.get_entry(es, 'twres/themes/font.xml')
font_xml = font_e['body'].decode('utf-8')
font_xml = re.sub(r'filename="[A-Za-z0-9_-]+\.ttf"', 'filename="NotoSansSC-Regular.ttf"', font_xml)
font_e['body'] = font_xml.encode('utf-8')

# 3) 新增 CJK 字体文件
font_sub = open('fonts/NotoSansSC-subset.ttf','rb').read()
N.set_entry(es, 'twres/fonts/NotoSansSC-Regular.ttf', font_sub, mode=0o100644, mtime=0)

# 4) 更新 ramdisk-files.sha256sum
sum_e = N.get_entry(es, 'ramdisk-files.sha256sum')
import hashlib
def sha(b): return hashlib.sha256(b).hexdigest()
if sum_e is not None:
    lines = sum_e['body'].decode('utf-8','replace').splitlines()
    kv, order = {}, []
    for ln in lines:
        if '  ' in ln:
            h, n = ln.split('  ', 1); kv[n.strip()] = h.strip(); order.append(n.strip())
    def upd(name, body):
        key = './' + name
        kv[key] = sha(body)
        if key not in order: order.append(key)
    upd('twres/languages/zh_CN.xml', zh_cn)
    upd('twres/fonts/NotoSansSC-Regular.ttf', font_sub)
    upd('twres/themes/font.xml', font_e['body'])
    N.set_entry(es, 'ramdisk-files.sha256sum', '\n'.join('%s  %s' % (kv[k], k) for k in order).encode(), mode=0o100644, mtime=0)
    print('sha256sum updated:', len(order))

new_cpio = N.write_newc(es)
gzc = gzip.compress(new_cpio, 9, mtime=0)
open('final_unpacked/ramdisk_final.cpio.gz','wb').write(gzc)
print('final ramdisk gz', len(gzc), 'sha', sha(gzc)[:16])

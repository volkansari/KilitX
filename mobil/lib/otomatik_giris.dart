// Otomatik giriş (yalnızca yönetici): seçilen bilgisayarların hangi hesapla şifre sormadan açılacağını
// değiştirir ya da otomatik girişi kapatır. Hesap listesini bilgisayarlar buluttaki durumlarına yazar.
//
// Komut (common/src/bulut.rs: Komut::OtomatikGiris) yönetici anahtarıyla şifrelenir; öğrenci
// bilgisayarındaki KilitX servisi anahtarı, zamanı ve hedefi kendisi doğrulayıp uygular. Windows hesabının
// şifresi de bu şifreli komutla gider.

import 'package:flutter/material.dart';

import 'bulut.dart';
import 'i18n.dart';

/// Bu bilgisayarda otomatik giriş ayarlanamıyorsa nedeni (`hesap` boşsa kapatma).
String? otomatikEngel(Bilgisayar p, String hesap) {
  final d = p.otomatikGiris;
  if (!p.online) return tr('kapalı');
  if (d == null) return tr('KilitX servisi çalışmıyor ya da sürüm eski (1.29 gerekir)');
  if (d.hata.isNotEmpty) return d.hata;
  if (hesap.isNotEmpty && !d.iceriyor(hesap)) return tr('\'{hesap}\' hesabı yok', {'hesap': hesap});
  return null;
}

/// Gönderilecek komut ve atlanan bilgisayarlar ("ad: neden"). Komut gidecek bilgisayar yoksa komut null.
({Map<String, dynamic>? komut, List<String> atlanan}) otomatikKomut(List<Bilgisayar> pcs, String hesap, String sifre) {
  final hedef = <String>[];
  final atlanan = <String>[];
  for (final p in pcs) {
    final engel = otomatikEngel(p, hesap);
    if (engel == null) {
      hedef.add(p.id);
    } else {
      atlanan.add('${p.ad}: $engel');
    }
  }
  final komut = hedef.isEmpty
      ? null
      : <String, dynamic>{
          'tur': 'otomatik_giris',
          'bilgisayarlar': hedef,
          'ayar': {'hesap': hesap, 'sifre': hesap.isEmpty ? '' : sifre},
        };
  return (komut: komut, atlanan: atlanan);
}

/// Hesap -> kaç bilgisayarda var (yalnızca ayarlanabilen bilgisayarlar).
Map<String, int> ortakHesaplar(List<Bilgisayar> pcs) {
  final out = <String, int>{};
  for (final p in pcs.where((p) => otomatikEngel(p, '') == null)) {
    for (final h in p.otomatikGiris!.hesaplar) {
      out[h] = (out[h] ?? 0) + 1;
    }
  }
  return Map.fromEntries(out.entries.toList()..sort((a, b) => a.key.compareTo(b.key)));
}

/// Hesap seçme penceresi. Dönen: gönderilecek komut (vazgeçildiyse null).
Future<Map<String, dynamic>?> otomatikGirisSor(BuildContext context, List<Bilgisayar> pcs) async {
  final hesaplar = ortakHesaplar(pcs);
  final usable = pcs.where((p) => otomatikEngel(p, '') == null).toList();
  if (usable.isEmpty) {
    await showDialog<void>(
      context: context,
      builder: (c) => AlertDialog(
        title: Text(tr('Otomatik giriş')),
        content: Text(tr('Seçilen bilgisayarların hiçbirinde otomatik giriş uzaktan ayarlanamıyor (bilgisayar açık olmalı ve KilitX 1.29 kurulu olmalı).')),
        actions: [TextButton(onPressed: () => Navigator.pop(c), child: Text(tr('Tamam')))],
      ),
    );
    return null;
  }
  final windows = usable.any((p) => p.otomatikGiris!.sifreGerekir);
  String hesap = hesaplar.isEmpty ? '' : (hesaplar.entries.toList()..sort((a, b) => b.value.compareTo(a.value))).first.key;
  final sifre = TextEditingController();
  bool kapat = false;
  final ok = await showDialog<bool>(
    context: context,
    builder: (c) => StatefulBuilder(
      builder: (c, set) {
        final eksik = usable.length - (hesaplar[hesap] ?? 0);
        return AlertDialog(
          title: Text(tr('Otomatik giriş')),
          content: SingleChildScrollView(
            child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
              Text(tr('Bilgisayar açılınca şifre sorulmadan seçilen hesapla oturum açılır; ekranı KilitX kilitler.')),
              const SizedBox(height: 12),
              for (final p in pcs)
                Padding(
                  padding: const EdgeInsets.symmetric(vertical: 2),
                  child: Text(
                    '${p.ad}: ${otomatikEngel(p, '') ?? (p.otomatikGiris!.hesap.isEmpty ? tr('kapalı') : p.otomatikGiris!.hesap)}',
                    style: Theme.of(c).textTheme.bodySmall,
                  ),
                ),
              const SizedBox(height: 12),
              DropdownButtonFormField<String>(
                value: hesap.isEmpty ? null : hesap,
                isExpanded: true,
                decoration: InputDecoration(labelText: tr('Hesap')),
                items: [
                  for (final e in hesaplar.entries)
                    DropdownMenuItem(
                      value: e.key,
                      child: Text(e.value == usable.length
                          ? e.key
                          : tr('{hesap} ({n}/{toplam} bilgisayarda)', {'hesap': e.key, 'n': e.value, 'toplam': usable.length})),
                    ),
                ],
                onChanged: (v) => set(() => hesap = v ?? ''),
              ),
              if (eksik > 0 && hesap.isNotEmpty)
                Padding(
                  padding: const EdgeInsets.only(top: 6),
                  child: Text(tr('\'{hesap}\' hesabı {n} bilgisayarda yok; onlar atlanır.', {'hesap': hesap, 'n': eksik}),
                      style: TextStyle(color: Colors.orange.shade800)),
                ),
              if (windows) ...[
                const SizedBox(height: 8),
                TextField(
                  controller: sifre,
                  obscureText: true,
                  decoration: InputDecoration(labelText: tr('Windows hesabının şifresi'), helperText: tr('PIN değil; şifresizse boş bırakın'), helperMaxLines: 2),
                ),
              ],
            ]),
          ),
          actions: [
            TextButton(onPressed: () => Navigator.pop(c, false), child: Text(tr('Vazgeç'))),
            TextButton(
              onPressed: () {
                kapat = true;
                Navigator.pop(c, true);
              },
              child: Text(tr('Kapat')),
            ),
            FilledButton(onPressed: hesap.isEmpty ? null : () => Navigator.pop(c, true), child: Text(tr('Aç'))),
          ],
        );
      },
    ),
  );
  final pw = sifre.text;
  sifre.clear();
  if (ok != true) return null;
  return otomatikKomut(pcs, kapat ? '' : hesap, pw).komut;
}

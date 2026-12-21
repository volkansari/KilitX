// Uygulamaları kaldır (yalnızca yönetici): seçilen bilgisayarlarda kurulu uygulamaları listeler, işaretlenenleri
// arka planda (öğrenciye soru sormadan) kaldırır. Listeyi bilgisayarlar buluttaki durumlarına yazar.
//
// Komut (common/src/bulut.rs: Komut::UygulamaKaldir) yönetici anahtarıyla şifrelenir; öğrenci
// bilgisayarındaki KilitX servisi anahtarı, zamanı ve hedefi kendisi doğrulayıp uygular.

import 'package:flutter/material.dart';

import 'bulut.dart';
import 'i18n.dart';

/// Bir uygulamanın seçilen bilgisayarlardaki özeti.
class UygulamaOzeti {
  int sayi = 0;
  final Set<String> surumler = {};

  /// Sessiz kaldırılabildiği bilgisayar sayısı
  int sessiz = 0;
}

/// Liste bildiren açık bilgisayarlar.
List<Bilgisayar> listeliler(List<Bilgisayar> pcs) => pcs.where((p) => p.online && p.uygulamalar != null).toList();

/// Uygulama adı -> özet (ada göre sıralı).
Map<String, UygulamaOzeti> uygulamaOzeti(List<Bilgisayar> pcs) {
  final out = <String, UygulamaOzeti>{};
  for (final p in listeliler(pcs)) {
    for (final u in p.uygulamalar!) {
      final o = out.putIfAbsent(u.ad, UygulamaOzeti.new);
      o.sayi++;
      if (u.surum.isNotEmpty) o.surumler.add(u.surum);
      if (u.sessiz) o.sessiz++;
    }
  }
  final keys = out.keys.toList()..sort((a, b) => a.toLowerCase().compareTo(b.toLowerCase()));
  return {for (final k in keys) k: out[k]!};
}

/// Gönderilecek komut ve atlanan bilgisayarlar ("ad: neden"). Komut yalnızca seçilen uygulamalardan en az
/// birinin kurulu olduğu bilgisayarlara gider; gidecek bilgisayar yoksa komut null.
({Map<String, dynamic>? komut, List<String> atlanan}) kaldirKomut(List<Bilgisayar> pcs, List<String> adlar) {
  final hedef = <String>[];
  final atlanan = <String>[];
  for (final p in pcs) {
    String? engel;
    if (!p.online) {
      engel = tr('kapalı');
    } else if (p.uygulamalar == null) {
      engel = tr('KilitX servisi çalışmıyor ya da sürüm eski (1.29 gerekir)');
    } else if (!p.uygulamalar!.any((u) => adlar.contains(u.ad))) {
      engel = tr('seçilen uygulamalar kurulu değil');
    }
    if (engel == null) {
      hedef.add(p.id);
    } else {
      atlanan.add('${p.ad}: $engel');
    }
  }
  final komut = hedef.isEmpty || adlar.isEmpty
      ? null
      : <String, dynamic>{'tur': 'uygulama_kaldir', 'bilgisayarlar': hedef, 'uygulamalar': adlar.take(100).toList()};
  return (komut: komut, atlanan: atlanan);
}

/// Uygulama seçme sayfası. Dönen (Navigator.pop): gönderilecek komut.
class UygulamaKaldirPage extends StatefulWidget {
  const UygulamaKaldirPage({super.key, required this.pcs});
  final List<Bilgisayar> pcs;

  @override
  State<UygulamaKaldirPage> createState() => _UygulamaKaldirPageState();
}

class _UygulamaKaldirPageState extends State<UygulamaKaldirPage> {
  final _ara = TextEditingController();
  final _secili = <String>{};

  @override
  void dispose() {
    _ara.dispose();
    super.dispose();
  }

  Future<void> _kaldir() async {
    final adlar = _secili.toList()..sort();
    final r = kaldirKomut(widget.pcs, adlar);
    final ok = await showDialog<bool>(
      context: context,
      builder: (c) => AlertDialog(
        title: Text(tr('Uygulamaları kaldır')),
        content: SingleChildScrollView(
          child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
            Text(tr('{uygulamalar} kalıcı olarak kaldırılacak. Emin misiniz?', {'uygulamalar': adlar.join(', ')})),
            if (r.atlanan.isNotEmpty) ...[
              const SizedBox(height: 8),
              Text(tr('Atlananlar: {liste}', {'liste': r.atlanan.join(', ')}), style: Theme.of(c).textTheme.bodySmall),
            ],
          ]),
        ),
        actions: [
          TextButton(onPressed: () => Navigator.pop(c, false), child: Text(tr('Vazgeç'))),
          FilledButton(
            style: FilledButton.styleFrom(backgroundColor: Colors.red.shade700),
            onPressed: r.komut == null ? null : () => Navigator.pop(c, true),
            child: Text(tr('Kaldır')),
          ),
        ],
      ),
    );
    if (ok == true && mounted) Navigator.pop(context, r.komut);
  }

  @override
  Widget build(BuildContext context) {
    final ozet = uygulamaOzeti(widget.pcs);
    final toplam = listeliler(widget.pcs).length;
    final f = _ara.text.toLowerCase();
    final liste = ozet.entries.where((e) => f.isEmpty || e.key.toLowerCase().contains(f)).toList();
    return Scaffold(
      appBar: AppBar(title: Text(tr('Uygulamaları kaldır'))),
      body: toplam == 0
          ? Padding(
              padding: const EdgeInsets.all(24),
              child: Text(tr('Seçilen bilgisayarların hiçbirinden uygulama listesi gelmedi (bilgisayar açık olmalı ve KilitX 1.29 kurulu olmalı).')),
            )
          : Column(children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
                child: TextField(
                  controller: _ara,
                  decoration: InputDecoration(prefixIcon: const Icon(Icons.search), hintText: tr('Uygulama ara'), border: const OutlineInputBorder()),
                  onChanged: (_) => setState(() {}),
                ),
              ),
              Padding(
                padding: const EdgeInsets.symmetric(horizontal: 16),
                child: Text(tr('Öğrenciye soru sorulmadan arka planda kaldırılır. {n} bilgisayarın listesi geldi.', {'n': toplam}),
                    style: Theme.of(context).textTheme.bodySmall),
              ),
              Expanded(
                child: ListView.builder(
                  itemCount: liste.length,
                  itemBuilder: (c, i) {
                    final e = liste[i];
                    final o = e.value;
                    final kaldirilabilir = o.sessiz > 0;
                    final alt = [
                      if (o.surumler.isNotEmpty) o.surumler.take(3).join(', '),
                      o.sayi == toplam ? tr('hepsinde') : tr('{n}/{toplam} bilgisayarda', {'n': o.sayi, 'toplam': toplam}),
                      if (o.sessiz < o.sayi) tr('{n} bilgisayarda sessiz kaldırılamıyor', {'n': o.sayi - o.sessiz}),
                    ].join(' · ');
                    return CheckboxListTile(
                      value: _secili.contains(e.key),
                      onChanged: kaldirilabilir ? (v) => setState(() => v == true ? _secili.add(e.key) : _secili.remove(e.key)) : null,
                      title: Text(e.key),
                      subtitle: Text(alt),
                      dense: true,
                    );
                  },
                ),
              ),
            ]),
      bottomNavigationBar: _secili.isEmpty
          ? null
          : SafeArea(
              child: Padding(
                padding: const EdgeInsets.all(12),
                child: FilledButton.icon(
                  style: FilledButton.styleFrom(backgroundColor: Colors.red.shade700),
                  onPressed: _kaldir,
                  icon: const Icon(Icons.cleaning_services_outlined),
                  label: Text(tr('{n} uygulamayı kaldır', {'n': _secili.length})),
                ),
              ),
            ),
    );
  }
}

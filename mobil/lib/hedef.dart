// Hedef seçimi: sınıflar (gruplar) ve tek tek bilgisayarlar ayrı ayrı seçilebilir.
//
// Hedef listesinde sınıf kendi adıyla, bilgisayar `@pc:<kimlik>|<ad>` biçiminde yer alır
// (common/src/models.rs: target_computer). 1.22 ve öncesi bilgisayarlar tek tek seçimi tanımaz ve uygulamaz.

import 'package:flutter/material.dart';

import 'bulut.dart';
import 'i18n.dart';

const _pcOnEki = '@pc:';

/// Seçilebilir bilgisayar (canlı durumdan ya da panelin yazdığı listeden).
class HedefPc {
  const HedefPc({required this.id, required this.ad, required this.grup, required this.surum});
  HedefPc.canli(Bilgisayar p) : this(id: p.id, ad: p.ad, grup: p.grup.trim(), surum: p.surum);
  HedefPc.durum(Map j)
      : this(id: '${j['no'] ?? ''}', ad: '${j['ad'] ?? ''}', grup: '${j['grup'] ?? ''}'.trim(), surum: '${j['surum'] ?? ''}');
  final String id;
  final String ad;
  final String grup;
  final String surum;

  String get hedef => '$_pcOnEki$id|$ad';
}

/// Hedef bir bilgisayarsa kimliği, sınıfsa null.
String? pcKimligi(String hedef) => hedef.startsWith(_pcOnEki) ? hedef.substring(_pcOnEki.length).split('|').first : null;

/// Gösterilecek ad: sınıf ya da bilgisayar adı.
String hedefAdi(String hedef) {
  if (pcKimligi(hedef) == null) return hedef.isEmpty ? tr('grupsuz') : hedef;
  final i = hedef.indexOf('|');
  return i < 0 ? hedef.substring(_pcOnEki.length) : hedef.substring(i + 1);
}

/// Komutun hedefi: null tüm bilgisayarlar, metin tek sınıf, liste seçim.
String hedefMetni(Object? hedef) => switch (hedef) {
      null => tr('tüm bilgisayarlar'),
      List<String> h => h.map(hedefAdi).join(', '),
      _ => hedefAdi('$hedef'),
    };

/// Seçim bu bilgisayarı kapsıyor mu?
bool kapsar(Iterable<String> secim, String id, String grup) =>
    secim.any((h) => pcKimligi(h) == null ? h.trim().toLowerCase() == grup.trim().toLowerCase() : pcKimligi(h) == id);

/// Komutların `grup` alanı. Tek sınıf eski biçimde gönderilir (1.22 ve öncesi de uygular).
Object komutHedefi(Set<String> secim) =>
    secim.length == 1 && pcKimligi(secim.first) == null ? secim.first : (secim.toList()..sort());

/// Seçime ekler / çıkarır. `tekSinif` (öğretmen): ya tek bir sınıf ya da bilgisayarlar seçilebilir.
Set<String> secimDegistir(Set<String> secim, String hedef, bool ekle, {bool tekSinif = false}) {
  final id = pcKimligi(hedef);
  final out = secim.where((h) => id == null ? h != hedef : pcKimligi(h) != id).toSet();
  if (!ekle) return out;
  if (tekSinif) id == null ? out.clear() : out.removeWhere((h) => pcKimligi(h) == null);
  return out..add(hedef);
}

/// Tek tek seçimi tanımayan sürüm mü? (1.23'ten önce)
bool secimDesteklemez(String surum) {
  final p = surum.split('.').map((e) => int.tryParse(e) ?? 0).toList();
  if (p.length < 2) return false;
  return p[0] < 1 || (p[0] == 1 && p[1] < 23);
}

/// Seçimi uygulamayacak eski bilgisayarlar için uyarı (yoksa boş).
class EskiSurumNotu extends StatelessWidget {
  const EskiSurumNotu({super.key, required this.pcs});

  /// Seçimin kapsadığı bilgisayarlar
  final Iterable<HedefPc> pcs;

  @override
  Widget build(BuildContext context) {
    final eski = pcs.where((p) => secimDesteklemez(p.surum)).map((p) => p.ad).toList();
    if (eski.isEmpty) return const SizedBox.shrink();
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 4),
      child: Text(
        tr('Bu seçimi uygulamak için KilitX 1.23 gerekir; eski sürümlü bilgisayarlar: {adlar}', {'adlar': eski.join(', ')}),
        style: const TextStyle(fontSize: 12, color: Colors.deepOrange),
      ),
    );
  }
}

/// Hedef seçimi: gruplar ve bilgisayarlar ayrı bölümlerde.
class HedefSecici extends StatelessWidget {
  const HedefSecici({
    super.key,
    required this.gruplar,
    required this.pcs,
    required this.secili,
    required this.onChanged,
    this.bosHepsi = true,
    this.tekSinif = false,
    this.etkin = true,
  });
  final List<String> gruplar;
  final List<HedefPc> pcs;
  final Set<String> secili;
  final ValueChanged<Set<String>> onChanged;

  /// Hiçbiri seçilmezse tüm bilgisayarlar (duyuru, bildirim, medya)
  final bool bosHepsi;
  final bool tekSinif;
  final bool etkin;

  Widget _cip(String yazi, String hedef, bool sec) => FilterChip(
        label: Text(yazi),
        selected: sec,
        onSelected: etkin ? (v) => onChanged(secimDegistir(secili, hedef, v, tekSinif: tekSinif)) : null,
      );

  @override
  Widget build(BuildContext context) {
    final sirali = [...pcs]..sort((a, b) {
        if (a.grup.isEmpty != b.grup.isEmpty) return a.grup.isEmpty ? 1 : -1;
        final g = a.grup.toLowerCase().compareTo(b.grup.toLowerCase());
        return g != 0 ? g : a.ad.toLowerCase().compareTo(b.ad.toLowerCase());
      });
    final ids = {for (final h in secili) pcKimligi(h)}..remove(null);
    const baslik = TextStyle(fontWeight: FontWeight.bold);
    return Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
      Text(secili.isEmpty
          ? (bosHepsi ? tr('Hedef: tüm bilgisayarlar') : tr('Hedef: seçilmedi'))
          : tr('Hedef: {siniflar}', {'siniflar': (secili.map(hedefAdi).toList()..sort()).join(', ')})),
      if (gruplar.isNotEmpty) ...[
        const SizedBox(height: 8),
        Text(tr('Gruplar'), style: baslik),
        Wrap(spacing: 6, children: [for (final g in gruplar) _cip(g, g, secili.contains(g))]),
      ],
      if (sirali.isNotEmpty) ...[
        const SizedBox(height: 8),
        Text(tr('Bilgisayarlar'), style: baslik),
        Wrap(spacing: 6, children: [
          for (final p in sirali) _cip(p.grup.isEmpty ? p.ad : '${p.ad} · ${p.grup}', p.hedef, ids.contains(p.id)),
        ]),
      ],
      if (ids.isNotEmpty) EskiSurumNotu(pcs: sirali.where((p) => ids.contains(p.id))),
    ]);
  }
}

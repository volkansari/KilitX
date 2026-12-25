// Sınav saatleri: planlama (tarih ve saat ya da haftalık tekrar, sınıf ve bilgisayar seçimi) ve elle
// yönetim (başlat, durdur, devam ettir, bitir).
//
// Sınav kaydının biçimi ve zamanlama kuralları common/src/sinav.rs ile aynıdır: elle yönetim (`run`)
// yalnızca o günkü oturuma uygulanır; tekrar eden sınavın sonraki günleri yine plana göre işler. Her
// değişiklik sınavın yeni hâliyle `sinav_ekle` işlemi olarak gönderilir; bilgisayarlar hemen uygular.

import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';

import 'bulut_sifre.dart' show newItemId;
import 'hedef.dart';
import 'i18n.dart';
import 'yonetim.dart';

// ---------------------------------------------------------------- Zamanlama (common/src/sinav.rs)

enum Asama { bekliyor, suruyor, durdu, bitti }

typedef Oturum = ({Asama asama, DateTime bitis, int kalan});

DateTime _gun(DateTime t) => DateTime(t.year, t.month, t.day);
DateTime? _tarih(Object? v) => v == null ? null : DateTime.tryParse('$v');
DateTime _an(DateTime d, int dk) => DateTime(d.year, d.month, d.day, 0, dk);
bool _ayniGun(DateTime? a, DateTime b) => a != null && a.year == b.year && a.month == b.month && a.day == b.day;
DateTime _saniye(DateTime t) => DateTime(t.year, t.month, t.day, t.hour, t.minute, t.second);

List<int> sinavGunleri(Map e) => ((e['days'] as List?) ?? const []).map((d) => (d as num).toInt()).toList();
int _bas(Map e) => (e['start_min'] as num?)?.toInt() ?? 0;
int _bit(Map e) => (e['end_min'] as num?)?.toInt() ?? 0;
int _sure(Map e) => (_bit(e) - _bas(e)).clamp(1, 24 * 60);
bool tekrarli(Map e) => sinavGunleri(e).isNotEmpty;

/// Plana göre bu gün sınav var mı?
bool sinavVar(Map e, DateTime d) {
  final ilk = _tarih(e['date']);
  if (!tekrarli(e)) return _ayniGun(ilk, d);
  final son = _tarih(e['until']);
  final g = _gun(d);
  return sinavGunleri(e).contains(d.weekday) && (ilk == null || !g.isBefore(_gun(ilk))) && (son == null || !g.isAfter(_gun(son)));
}

(DateTime, DateTime)? _plan(Map e, DateTime d) => sinavVar(e, d) ? (_an(d, _bas(e)), _an(d, _bit(e))) : null;

Map? _oturum(Map e, DateTime now) {
  final r = e['run'];
  if (r is! Map) return null;
  final bas = _tarih(r['start']), bit = _tarih(r['end']);
  if (bas == null || bit == null) return null;
  if (_ayniGun(_tarih(r['date']), now)) return r;
  return r['finished'] != true && !bas.isAfter(now) && now.isBefore(bit) ? r : null;
}

/// Şu an süren (ya da durdurulmuş) oturum.
Oturum? sinavOturumu(Map e, DateTime now) {
  final r = _oturum(e, now);
  if (r != null) {
    if (r['finished'] == true) return null;
    final bas = _tarih(r['start'])!, bit = _tarih(r['end'])!;
    final dur = _tarih(r['paused_at']);
    if (dur != null) return (asama: Asama.durdu, bitis: bit, kalan: bit.difference(dur).inSeconds.clamp(0, 1 << 30));
    return !bas.isAfter(now) && now.isBefore(bit) ? (asama: Asama.suruyor, bitis: bit, kalan: bit.difference(now).inSeconds) : null;
  }
  final p = _plan(e, now);
  if (p == null || now.isBefore(p.$1) || !now.isBefore(p.$2)) return null;
  return (asama: Asama.suruyor, bitis: p.$2, kalan: p.$2.difference(now).inSeconds);
}

Asama sinavAsamasi(Map e, DateTime now) {
  final o = sinavOturumu(e, now);
  if (o != null) return o.asama;
  final r = _oturum(e, now);
  if (r != null) return r['finished'] == true || !now.isBefore(_tarih(r['end'])!) ? Asama.bitti : Asama.bekliyor;
  final p = _plan(e, now);
  return p != null && !now.isBefore(p.$2) ? Asama.bitti : Asama.bekliyor;
}

Map<String, dynamic> _kopya(Map e) => jsonDecode(jsonEncode(e)) as Map<String, dynamic>;

Map _oturumAc(Map<String, dynamic> e, DateTime now) {
  final var_ = _oturum(e, now);
  if (var_ != null) return var_;
  final p = _plan(e, now);
  final (bas, bit) = p != null && now.isBefore(p.$2)
      ? (p.$1.isBefore(now) ? p.$1 : now, p.$2)
      : (now, now.add(Duration(minutes: _sure(e))));
  final r = <String, dynamic>{'date': dateStr(now), 'start': dateTimeStr(bas), 'end': dateTimeStr(bit), 'finished': false};
  e['run'] = r;
  return r;
}

/// Şimdi başlatır: planlanan saat içindeyse planlanan bitişte, değilse sınav süresi sonunda biter.
Map<String, dynamic> sinavBaslat(Map e, DateTime now) {
  now = _saniye(now);
  if (sinavAsamasi(e, now) == Asama.durdu) return sinavDevam(e, now);
  final s = _kopya(e);
  final eski = _oturum(s, now);
  if (eski != null && (eski['finished'] == true || !now.isBefore(_tarih(eski['end'])!))) s.remove('run');
  final p = _plan(s, now);
  final plan = p != null && now.isBefore(p.$2);
  final r = _oturumAc(s, now);
  r['paused_at'] = null;
  r['finished'] = false;
  if (_tarih(r['start'])!.isAfter(now) || !plan) r['start'] = dateTimeStr(now);
  if (!plan && !_tarih(r['end'])!.isAfter(now)) r['end'] = dateTimeStr(now.add(Duration(minutes: _sure(s))));
  return s;
}

/// Durdurur: kalan süre donar.
Map<String, dynamic> sinavDurdur(Map e, DateTime now) {
  now = _saniye(now);
  final s = _kopya(e);
  if (sinavAsamasi(s, now) == Asama.suruyor) _oturumAc(s, now)['paused_at'] = dateTimeStr(now);
  return s;
}

/// Devam ettirir: bitiş, durdurulan süre kadar ileri kayar.
Map<String, dynamic> sinavDevam(Map e, DateTime now) {
  now = _saniye(now);
  final s = _kopya(e);
  if (sinavAsamasi(s, now) != Asama.durdu) return s;
  final r = _oturumAc(s, now);
  final dur = _tarih(r['paused_at']);
  r['paused_at'] = null;
  if (dur != null) r['end'] = dateTimeStr(_tarih(r['end'])!.add(now.difference(dur)));
  return s;
}

/// Şimdi bitirir.
Map<String, dynamic> sinavBitir(Map e, DateTime now) {
  now = _saniye(now);
  final s = _kopya(e);
  final a = sinavAsamasi(s, now);
  if (a != Asama.suruyor && a != Asama.durdu) return s;
  final r = _oturumAc(s, now);
  r['paused_at'] = null;
  r['finished'] = true;
  final bit = _tarih(r['end'])!;
  if (now.isBefore(bit)) r['end'] = dateTimeStr(now);
  return s;
}

/// `from` günü ya da sonrasında plana göre ilk sınav günü (bir yıl içinde).
DateTime? sonrakiGun(Map e, DateTime from) {
  for (var i = 0; i <= 366; i++) {
    final d = DateTime(from.year, from.month, from.day + i);
    if (sinavVar(e, d)) return d;
  }
  return null;
}

/// Artık hiç gerçekleşmeyecek sınav mı?
bool sinavGecti(Map e, DateTime today) {
  final r = e['run'];
  final t = _gun(today);
  if (r is Map) {
    final d = _tarih(r['date']), bit = _tarih(r['end']);
    if ((d != null && !_gun(d).isBefore(t)) || (bit != null && !_gun(bit).isBefore(t))) return false;
  }
  final son = tekrarli(e) ? _tarih(e['until']) : _tarih(e['date']);
  return son != null && _gun(son).isBefore(t);
}

String kalanMetni(int sn) {
  final s = sn < 0 ? 0 : sn;
  final h = s ~/ 3600, m = s ~/ 60 % 60, x = s % 60;
  return h > 0 ? '$h:${two(m)}:${two(x)}' : '${two(m)}:${two(x)}';
}

/// "05.01.2027 · 10:00 – 10:40" ya da "Her Salı, Çarşamba · 10:00 – 10:40 · 05.01.2027 – 30.06.2027"
String planMetni(Map e) {
  final saat = '${hhmm(_bas(e))} – ${hhmm(_bit(e))}';
  if (!tekrarli(e)) return '${showDate('${e['date'] ?? ''}')} · $saat';
  final adlar = gunAdlari();
  var s = '${tr('Her {gunler}', {'gunler': sinavGunleri(e).where((d) => d >= 1 && d <= 7).map((d) => adlar[d - 1]).join(', ')})} · $saat';
  final ilk = e['date'], son = e['until'];
  if (ilk != null && son != null) {
    s += ' · ${showDate('$ilk')} – ${showDate('$son')}';
  } else if (ilk != null) {
    s += ' · ${tr('{tarih} tarihinden itibaren', {'tarih': showDate('$ilk')})}';
  } else if (son != null) {
    s += ' · ${tr('{tarih} tarihine kadar', {'tarih': showDate('$son')})}';
  }
  return s;
}

// ---------------------------------------------------------------- Liste

/// Yönetici sekmesi: sınavlar, durumları ve başlat / durdur / devam / bitir düğmeleri.
class SinavlarView extends StatefulWidget {
  const SinavlarView({super.key, required this.ctx});
  final AdminCtx ctx;

  @override
  State<SinavlarView> createState() => _SinavlarViewState();
}

class _SinavlarViewState extends State<SinavlarView> {
  Timer? _saat;

  @override
  void initState() {
    super.initState();
    // Kalan süreler canlı görünsün.
    _saat = Timer.periodic(const Duration(seconds: 1), (_) {
      if (mounted) setState(() {});
    });
  }

  @override
  void dispose() {
    _saat?.cancel();
    super.dispose();
  }

  AdminCtx get ctx => widget.ctx;

  Future<void> _gonder(Map<String, dynamic> sinav, String done) =>
      ctx.change(context, {'tur': 'sinav_ekle', 'sinav': sinav}, done: done);

  Future<void> _duzenle(Map? e) async {
    final r = await Navigator.push<(Map<String, dynamic>, bool)>(
      context,
      MaterialPageRoute(builder: (_) => SinavForm(groups: ctx.allGroups, pcs: ctx.allPcs, sinav: e)),
    );
    if (r == null || !mounted) return;
    final (sinav, baslat) = r;
    await _gonder(baslat ? sinavBaslat(sinav, DateTime.now()) : sinav, baslat ? tr('Sınav başlatıldı') : tr('Sınav kaydedildi'));
  }

  (String, Color) _durum(Map e, DateTime now) {
    final o = sinavOturumu(e, now);
    final a = sinavAsamasi(e, now);
    if (a == Asama.suruyor) return (tr('Sürüyor · kalan {sure}', {'sure': kalanMetni(o?.kalan ?? 0)}), Colors.green.shade700);
    if (a == Asama.durdu) return (tr('Durduruldu · kalan {sure}', {'sure': kalanMetni(o?.kalan ?? 0)}), Colors.orange.shade800);
    if (a == Asama.bitti) return (tr('Bugünkü sınav bitti'), Colors.grey);
    final d = sonrakiGun(e, now);
    if (d != null && _ayniGun(d, now)) return (tr('Bugün {saat}', {'saat': hhmm(_bas(e))}), Colors.blue.shade700);
    if (d != null) return (tr('Sonraki: {tarih}', {'tarih': showDate(dateStr(d))}), Colors.grey);
    return (sinavGecti(e, now) ? tr('Geçti') : tr('Planlanmış gün yok'), Colors.grey);
  }

  Widget _kart(Map e, DateTime now) {
    final (durum, renk) = _durum(e, now);
    final asama = sinavAsamasi(e, now);
    final ad = '${e['title']}';
    return Card(
      margin: const EdgeInsets.fromLTRB(12, 6, 12, 6),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(16, 12, 8, 8),
        child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Row(children: [
            Expanded(child: Text(ad, style: const TextStyle(fontSize: 16, fontWeight: FontWeight.bold))),
            IconButton(tooltip: tr('Düzenle'), icon: const Icon(Icons.edit_outlined), onPressed: () => _duzenle(e)),
            IconButton(
              tooltip: tr('Sil'),
              icon: const Icon(Icons.delete_outline),
              onPressed: () async {
                if (await confirm(context, tr('Sınavı sil'), tr('"{baslik}" silinsin mi?', {'baslik': ad}), ok: tr('Sil')) && mounted) {
                  await ctx.change(context, {'tur': 'sinav_sil', 'no': e['id']}, done: tr('Sınav silindi'));
                }
              },
            ),
          ]),
          Text(durum, style: TextStyle(color: renk, fontWeight: FontWeight.w600)),
          const SizedBox(height: 2),
          Text(planMetni(e)),
          Text(groupsText(e['groups']), style: Theme.of(context).textTheme.bodySmall),
          const SizedBox(height: 6),
          Wrap(spacing: 8, runSpacing: 4, children: [
            if (asama == Asama.suruyor) ...[
              FilledButton.tonalIcon(
                onPressed: () => _gonder(sinavDurdur(e, DateTime.now()), tr('Sınav durduruldu')),
                icon: const Icon(Icons.pause),
                label: Text(tr('Durdur')),
              ),
              OutlinedButton.icon(onPressed: () => _bitir(e), icon: const Icon(Icons.stop), label: Text(tr('Bitir'))),
            ] else if (asama == Asama.durdu) ...[
              FilledButton.icon(
                onPressed: () => _gonder(sinavDevam(e, DateTime.now()), tr('Sınava devam ediliyor')),
                icon: const Icon(Icons.play_arrow),
                label: Text(tr('Devam ettir')),
              ),
              OutlinedButton.icon(onPressed: () => _bitir(e), icon: const Icon(Icons.stop), label: Text(tr('Bitir'))),
            ] else
              FilledButton.icon(
                onPressed: () => _gonder(sinavBaslat(e, DateTime.now()), tr('Sınav başlatıldı')),
                icon: const Icon(Icons.play_arrow),
                label: Text(tr('Şimdi başlat')),
              ),
          ]),
        ]),
      ),
    );
  }

  Future<void> _bitir(Map e) async {
    if (await confirm(context, tr('Sınavı bitir'), tr('"{baslik}" şimdi bitirilsin mi?', {'baslik': e['title']}), ok: tr('Bitir')) &&
        mounted) {
      await _gonder(sinavBitir(e, DateTime.now()), tr('Sınav bitirildi'));
    }
  }

  @override
  Widget build(BuildContext context) {
    final now = DateTime.now();
    final items = ctx.list('sinavlar').whereType<Map>().toList()
      ..sort((a, b) {
        final ga = sinavGecti(a, now) ? 1 : 0, gb = sinavGecti(b, now) ? 1 : 0;
        if (ga != gb) return ga - gb;
        final da = sonrakiGun(a, now), db = sonrakiGun(b, now);
        if (da != db) return da == null ? 1 : (db == null ? -1 : da.compareTo(db));
        return _bas(a).compareTo(_bas(b));
      });
    final destek = ctx.state?['sinavlar'] is List;
    return Scaffold(
      floatingActionButton: FloatingActionButton.extended(
        heroTag: 'sinav',
        onPressed: () => _duzenle(null),
        icon: const Icon(Icons.add),
        label: Text(tr('Sınav')),
      ),
      body: ListView(padding: const EdgeInsets.only(bottom: 96), children: [
        if (ctx.state == null) const NoStateCard(),
        PendingNote(ctx: ctx),
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
          child: Text(
            tr('Sınav süresince ders saatleri yerine sınav saatleri geçerlidir. Bilgisayarlar kilitlenir, kilit ekranında büyük harflerle "Sınav Saati" yazar; resim, video ve duyurular gösterilmez.'),
            style: Theme.of(context).textTheme.bodySmall,
          ),
        ),
        if (ctx.state != null && !destek)
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 4, 16, 4),
            child: Text(
              tr('Yönetim paneli sınav saatlerini bilmiyor; panel güncellenene kadar sınavlar yalnızca bilgisayarlara uygulanır.'),
              style: const TextStyle(color: Colors.deepOrange, fontSize: 12),
            ),
          ),
        if (ctx.state != null && items.isEmpty) Padding(padding: const EdgeInsets.all(24), child: Text(tr('Sınav yok.'))),
        for (final e in items) _kart(e, now),
      ]),
    );
  }
}

// ---------------------------------------------------------------- Form

/// Yeni ya da düzenlenen sınav. Sonuç: (sınav, şimdi başlatılsın mı).
class SinavForm extends StatefulWidget {
  const SinavForm({super.key, required this.groups, required this.pcs, this.sinav});
  final List<String> groups;
  final List<HedefPc> pcs;
  final Map? sinav;

  @override
  State<SinavForm> createState() => _SinavFormState();
}

class _SinavFormState extends State<SinavForm> {
  final _title = TextEditingController();
  bool _tekrar = false;
  DateTime _ilkGun = DateTime.now();
  final Set<int> _gunler = {};
  DateTime? _son;
  late int _basDk;
  late int _bitDk;
  Set<String> _hedef = {};

  @override
  void initState() {
    super.initState();
    final e = widget.sinav;
    final now = DateTime.now();
    _basDk = ((now.hour * 60 + now.minute) ~/ 5 * 5 + 10).clamp(0, 22 * 60);
    _bitDk = _basDk + 40;
    if (e != null) {
      _title.text = '${e['title'] ?? ''}';
      _tekrar = tekrarli(e);
      _ilkGun = _tarih(e['date']) ?? now;
      _gunler.addAll(sinavGunleri(e));
      _son = _tarih(e['until']);
      _basDk = (e['start_min'] as num?)?.toInt() ?? _basDk;
      _bitDk = (e['end_min'] as num?)?.toInt() ?? _bitDk;
      _hedef = ((e['groups'] as List?) ?? const []).map((g) => '$g').toSet();
    }
  }

  Future<int?> _saatSec(int dk) async {
    final t = await showTimePicker(
      context: context,
      initialTime: TimeOfDay(hour: dk ~/ 60, minute: dk % 60),
      builder: (c, child) => MediaQuery(data: MediaQuery.of(c).copyWith(alwaysUse24HourFormat: true), child: child!),
    );
    return t == null ? null : t.hour * 60 + t.minute;
  }

  Future<DateTime?> _tarihSec(DateTime value) {
    final now = DateTime.now();
    final ilk = value.isBefore(now) ? value : now;
    return showDatePicker(context: context, initialDate: value, firstDate: ilk, lastDate: now.add(const Duration(days: 730)));
  }

  void _kaydet(bool baslat) {
    final ad = _title.text.trim();
    if (ad.isEmpty) return toast(context, tr('Sınav adını yazın'));
    if (_bitDk <= _basDk) return toast(context, tr('Bitiş başlangıçtan sonra olmalı'));
    if (_tekrar && _gunler.isEmpty) return toast(context, tr('Tekrar günlerinden en az birini seçin'));
    if (_tekrar && _son != null && _son!.isBefore(_gun(_ilkGun))) return toast(context, tr('Son gün ilk günden önce olamaz'));
    final e = widget.sinav;
    final sinav = <String, dynamic>{
      'id': e?['id'] ?? newItemId(),
      'title': ad,
      'groups': _hedef.toList()..sort(),
      'date': dateStr(_ilkGun),
      'days': _tekrar ? (_gunler.toList()..sort()) : <int>[],
      'until': _tekrar && _son != null ? dateStr(_son!) : null,
      'start_min': _basDk,
      'end_min': _bitDk,
      if (e?['run'] != null) 'run': e!['run'],
    };
    Navigator.pop(context, (sinav, baslat));
  }

  @override
  Widget build(BuildContext context) {
    final adlar = gunAdlari();
    return Scaffold(
      appBar: AppBar(
        title: Text(widget.sinav == null ? tr('Yeni sınav') : tr('Sınavı düzenle')),
        actions: [TextButton(onPressed: () => _kaydet(false), child: Text(tr('Kaydet')))],
      ),
      body: ListView(padding: const EdgeInsets.all(16), children: [
        TextField(controller: _title, decoration: InputDecoration(labelText: tr('Sınav adı'), hintText: tr('ör. 10. sınıflar matematik sınavı'))),
        const SizedBox(height: 12),
        SegmentedButton<bool>(
          segments: [
            ButtonSegment(value: false, label: Text(tr('Tek seferlik')), icon: const Icon(Icons.event)),
            ButtonSegment(value: true, label: Text(tr('Her hafta')), icon: const Icon(Icons.repeat)),
          ],
          selected: {_tekrar},
          onSelectionChanged: (s) => setState(() => _tekrar = s.first),
        ),
        ListTile(
          contentPadding: EdgeInsets.zero,
          leading: const Icon(Icons.event),
          title: Text(_tekrar ? tr('İlk gün') : tr('Tarih')),
          subtitle: Text(showDate(dateStr(_ilkGun))),
          onTap: () async {
            final d = await _tarihSec(_ilkGun);
            if (d != null) setState(() => _ilkGun = d);
          },
        ),
        if (_tekrar) ...[
          Text(tr('Günler'), style: const TextStyle(fontWeight: FontWeight.bold)),
          Wrap(spacing: 6, children: [
            for (var d = 1; d <= 7; d++)
              FilterChip(
                label: Text(adlar[d - 1]),
                selected: _gunler.contains(d),
                onSelected: (v) => setState(() => v ? _gunler.add(d) : _gunler.remove(d)),
              ),
          ]),
          SwitchListTile(
            contentPadding: EdgeInsets.zero,
            title: Text(tr('Son gün')),
            subtitle: Text(_son == null ? tr('süresiz') : showDate(dateStr(_son!))),
            value: _son != null,
            onChanged: (v) async {
              if (!v) {
                setState(() => _son = null);
                return;
              }
              final d = await _tarihSec(_ilkGun.add(const Duration(days: 90)));
              if (d != null) setState(() => _son = d);
            },
          ),
        ],
        Row(children: [
          Expanded(
            child: ListTile(
              contentPadding: EdgeInsets.zero,
              leading: const Icon(Icons.schedule),
              title: Text(tr('Başlangıç')),
              subtitle: Text(hhmm(_basDk)),
              onTap: () async {
                final t = await _saatSec(_basDk);
                if (t != null) setState(() => _basDk = t);
              },
            ),
          ),
          Expanded(
            child: ListTile(
              contentPadding: EdgeInsets.zero,
              title: Text(tr('Bitiş')),
              subtitle: Text(_bitDk > _basDk ? '${hhmm(_bitDk)} · ${tr('{n} dk', {'n': _bitDk - _basDk})}' : hhmm(_bitDk),
                  style: _bitDk > _basDk ? null : const TextStyle(color: Colors.red)),
              onTap: () async {
                final t = await _saatSec(_bitDk);
                if (t != null) setState(() => _bitDk = t);
              },
            ),
          ),
        ]),
        const Divider(),
        HedefSecici(gruplar: widget.groups, pcs: widget.pcs, secili: _hedef, onChanged: (g) => setState(() => _hedef = g)),
        const SizedBox(height: 24),
        FilledButton.icon(onPressed: () => _kaydet(true), icon: const Icon(Icons.play_arrow), label: Text(tr('Kaydet ve şimdi başlat'))),
      ]),
    );
  }
}

// Mobil bulut ekranları: öğretmen giriş yaptığı (kodunu girdiği ya da QR kodunu okuttuğu) tahtaların
// sınıflarını kilitler / açar ve o sınıflara dosya gönderir (bkz. giris.dart); yönetici ayrıca mesaj, zil, güç ve
// uyandırma komutları gönderir, duyuru / bildirim / kilit ekranı medyası ekler, okul bilgilerini,
// ders ve sınav saatlerini (sinav.dart), ayarları, grupları ve anahtarları düzenler.
//
// Komutlar açık bilgisayarlara birkaç saniyede ulaşır. Kalıcı değişiklikler bilgisayarlara hemen
// uygulanır; yönetim paneli açılınca kendi verisine alır. Yönetim paneli telefona yalnızca durumu
// (ayarlar, listeler) yazar; panel kapalıyken telefon kendi gönderdiği değişiklikleri üstüne ekleyerek gösterir.

import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:image_picker/image_picker.dart';
import 'package:qr_flutter/qr_flutter.dart';

import 'bulut.dart';
import 'bulut_sifre.dart';
import 'giris.dart';
import 'hedef.dart';
import 'i18n.dart';
import 'main.dart' show MobileKey;
import 'otomatik_giris.dart';
import 'uygulama.dart';
import 'oynat.dart';
import 'sinav.dart';
import 'tahta.dart' show DosyaGonderPage;
import 'totp.dart';

// ---------------------------------------------------------------- Yardımcılar

String two(int n) => n.toString().padLeft(2, '0');
String dateStr(DateTime d) => '${d.year}-${two(d.month)}-${two(d.day)}';
String dateTimeStr(DateTime d) => '${dateStr(d)}T${two(d.hour)}:${two(d.minute)}:${two(d.second)}';
String showDate(String iso) {
  final d = DateTime.tryParse(iso);
  return d == null ? iso : '${two(d.day)}.${two(d.month)}.${d.year}';
}

String hhmm(int min) => '${two(min ~/ 60)}:${two(min % 60)}';

void toast(BuildContext context, String text) {
  ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(text)));
}

Future<bool> confirm(BuildContext context, String title, String body, {String? ok}) async {
  final r = await showDialog<bool>(
    context: context,
    builder: (c) => AlertDialog(
      title: Text(title),
      content: Text(body),
      actions: [
        TextButton(onPressed: () => Navigator.pop(c, false), child: Text(tr('Vazgeç'))),
        FilledButton(onPressed: () => Navigator.pop(c, true), child: Text(ok ?? tr('Tamam'))),
      ],
    ),
  );
  return r == true;
}

/// Anahtar silinmişse okul ekranlarından çıkılır ve nedeni gösterilir.
void leaveRevoked(BuildContext context, AnahtarGecersiz e) {
  final messenger = ScaffoldMessenger.of(context);
  Navigator.of(context).popUntil((r) => r.isFirst);
  messenger.showSnackBar(SnackBar(content: Text(e.message), duration: const Duration(seconds: 8)));
}

/// İşlemi çalıştırır; hatayı gösterir. Başarılıysa true.
Future<bool> run(BuildContext context, Future<void> Function() f, {String? done}) async {
  try {
    await f();
    if (context.mounted && done != null) toast(context, done);
    return true;
  } on AnahtarGecersiz catch (e) {
    if (context.mounted) leaveRevoked(context, e);
    return false;
  } catch (e) {
    if (context.mounted) toast(context, tr('Hata: {hata}', {'hata': e}));
    return false;
  }
}

// ---------------------------------------------------------------- Ana sayfa

class OkulPage extends StatefulWidget {
  const OkulPage({super.key, required this.anahtar});
  final MobileKey anahtar;

  @override
  State<OkulPage> createState() => _OkulPageState();
}

class _OkulPageState extends State<OkulPage> {
  Okul? _okul;
  String? _error;

  /// Panelin durumu + bu telefonun bekleyen değişiklikleri (yönetici)
  Map<String, dynamic>? _state;
  bool _statePending = false;
  Timer? _check;

  @override
  void initState() {
    super.initState();
    _connect();
    // Anahtar panelde silinirse açık ekran da kapanır; ortak anahtar yenilendiyse yeniden bağlanır.
    _check = Timer.periodic(const Duration(seconds: 30), (_) => _recheck());
  }

  @override
  void dispose() {
    _check?.cancel();
    super.dispose();
  }

  Future<void> _recheck() async {
    final k = widget.anahtar;
    if (_okul == null) return;
    try {
      final okul = await Okul.connect(sid: k.okul, no: k.no, secret: k.secret, vt: k.vt);
      if (mounted) setState(() => _okul = okul);
    } on AnahtarGecersiz catch (e) {
      _check?.cancel();
      if (mounted) leaveRevoked(context, e);
    } catch (_) {
      // İnternet kesintisi: sonra yeniden denenir.
    }
  }

  Future<void> _connect() async {
    setState(() => _error = null);
    try {
      final k = widget.anahtar;
      final okul = await Okul.connect(sid: k.okul, no: k.no, secret: k.secret, vt: k.vt);
      if (!mounted) return;
      setState(() => _okul = okul);
      if (okul.admin) await _reload();
    } catch (e) {
      if (mounted) setState(() => _error = e.toString());
    }
  }

  Future<void> _reload() async {
    final okul = _okul;
    if (okul == null || !okul.admin) return;
    try {
      final st = await okul.adminState();
      final pending = await Bekleyen.prune(okul.sid, st?['son']?.toString() ?? '');
      if (!mounted) return;
      setState(() {
        _state = st == null ? null : applyPending(st, pending);
        _statePending = pending.isNotEmpty;
      });
    } catch (e) {
      if (mounted) toast(context, tr('Yönetim durumu okunamadı: {hata}', {'hata': e}));
    }
  }

  @override
  Widget build(BuildContext context) {
    final okul = _okul;
    final title = Text(widget.anahtar.name);
    if (okul == null) {
      return Scaffold(
        appBar: AppBar(title: title),
        body: Center(
          child: Padding(
            padding: const EdgeInsets.all(32),
            child: _error == null
                ? const CircularProgressIndicator()
                : Column(mainAxisSize: MainAxisSize.min, children: [
                    const Icon(Icons.cloud_off, size: 64),
                    const SizedBox(height: 16),
                    Text(_error!, textAlign: TextAlign.center),
                    const SizedBox(height: 16),
                    FilledButton(onPressed: _connect, child: Text(tr('Tekrar dene'))),
                  ]),
          ),
        ),
      );
    }
    if (!okul.admin) {
      return Scaffold(appBar: AppBar(title: title), body: SiniflarView(okul: okul, state: null));
    }
    final ctx = AdminCtx(okul, _state, _statePending, _reload);
    return DefaultTabController(
      length: 7,
      child: Scaffold(
        appBar: AppBar(
          title: title,
          actions: [IconButton(onPressed: _reload, icon: const Icon(Icons.refresh), tooltip: tr('Yenile'))],
          bottom: TabBar(isScrollable: true, tabAlignment: TabAlignment.start, tabs: [
            Tab(icon: const Icon(Icons.meeting_room_outlined), text: tr('Sınıflar')),
            Tab(icon: const Icon(Icons.assignment_outlined), text: tr('Sınavlar')),
            Tab(icon: const Icon(Icons.campaign_outlined), text: tr('Duyurular')),
            Tab(icon: const Icon(Icons.notifications_outlined), text: tr('Bildirimler')),
            Tab(icon: const Icon(Icons.perm_media_outlined), text: tr('Medya')),
            Tab(icon: const Icon(Icons.settings_outlined), text: tr('Ayarlar')),
            Tab(icon: const Icon(Icons.key_outlined), text: tr('Anahtarlar')),
          ]),
        ),
        body: TabBarView(children: [
          SiniflarView(okul: okul, state: _state),
          SinavlarView(ctx: ctx),
          DuyurularView(ctx: ctx),
          BildirimlerView(ctx: ctx),
          MedyaView(ctx: ctx),
          AyarlarView(ctx: ctx),
          AnahtarlarView(ctx: ctx, own: widget.anahtar.no),
        ]),
      ),
    );
  }
}

/// Yönetici sekmelerinin ortak bağlamı.
class AdminCtx {
  AdminCtx(this.okul, this.state, this.pending, this.reload);
  final Okul okul;
  final Map<String, dynamic>? state;
  final bool pending;
  final Future<void> Function() reload;

  List<dynamic> list(String k) => (state?[k] as List?) ?? const [];

  List<String> get allGroups {
    final g = <String>{...list('gruplar_hepsi').map((e) => e.toString()), ...list('gruplar').map((e) => e.toString())};
    return g.where((e) => e.trim().isNotEmpty).toList()..sort();
  }

  List<HedefPc> get allPcs => list('bilgisayarlar').whereType<Map>().map(HedefPc.durum).where((p) => p.id.isNotEmpty).toList();

  /// Değişikliği gönderir ve görünümü yeniler.
  Future<bool> change(BuildContext context, Map<String, dynamic> islem, {String? done}) async {
    final ok = await run(context, () => okul.change(islem),
        done: done ?? tr('Kaydedildi. Açık bilgisayarlar hemen uygular; yönetim paneli açılınca kendi verisine alır.'));
    if (ok) await reload();
    return ok;
  }
}

/// Panel durumu henüz yoksa gösterilen uyarı.
class NoStateCard extends StatelessWidget {
  const NoStateCard({super.key});

  @override
  Widget build(BuildContext context) {
    return Card(
      margin: const EdgeInsets.all(16),
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Text(
          tr('Yönetim panelinin durumu henüz buluta yazılmamış. Yönetim panelini bir kez açın '
              '(Ayarlar → Mobil bölümünde köprü açık olmalı). Sonrasında panel kapalıyken de buradan yönetebilirsiniz.'),
        ),
      ),
    );
  }
}

class PendingNote extends StatelessWidget {
  const PendingNote({super.key, required this.ctx});
  final AdminCtx ctx;

  @override
  Widget build(BuildContext context) {
    if (!ctx.pending) return const SizedBox.shrink();
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 8, 16, 0),
      child: Text(
        tr('Bazı değişiklikleriniz bilgisayarlara gönderildi; yönetim paneli açılınca onun listesine de eklenecek.'),
        style: Theme.of(context).textTheme.bodySmall,
      ),
    );
  }
}

// ---------------------------------------------------------------- Sınıflar

class SiniflarView extends StatefulWidget {
  const SiniflarView({super.key, required this.okul, required this.state});
  final Okul okul;
  final Map<String, dynamic>? state;

  @override
  State<SiniflarView> createState() => _SiniflarViewState();
}

class _SiniflarViewState extends State<SiniflarView> with AutomaticKeepAliveClientMixin {
  List<Bilgisayar>? _pcs;
  String? _error;

  /// Öğretmen anahtarı: bugün giriş yapılan sınıflar (yöneticide kullanılmaz)
  Set<String> _mine = {};

  /// Birlikte yönetilecek sınıflar ve bilgisayarlar (bkz. hedef.dart)
  Set<String> _secim = {};
  Timer? _timer;

  @override
  bool get wantKeepAlive => true;

  @override
  void initState() {
    super.initState();
    _load();
    _timer = Timer.periodic(const Duration(seconds: 20), (_) => _load());
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  Future<void> _load() async {
    try {
      final v = await widget.okul.computers();
      final mine = admin ? <String>{} : await teacherGroups(widget.okul.teacher, v);
      if (mounted) {
        setState(() {
          _pcs = v;
          _mine = mine;
          // Artık görünmeyen sınıf ya da bilgisayar seçili kalmasın.
          _secim = _secim.where((h) => v.any((p) => _gorunur(p) && kapsar([h], p.id, p.grup))).toSet();
          _error = null;
        });
      }
    } catch (e) {
      if (mounted) setState(() => _error = e.toString());
    }
  }

  bool get admin => widget.okul.admin;

  /// Öğretmen yalnızca giriş yaptığı sınıfları görür.
  bool _gorunur(Bilgisayar p) => admin || _mine.contains(p.grup.trim());

  void _sec(String hedef, bool? ekle) => setState(() => _secim = secimDegistir(_secim, hedef, ekle == true, tekSinif: !admin));

  Widget _secimCubugu(List<Bilgisayar> pcs) {
    final secilen = pcs.where((p) => _gorunur(p) && kapsar(_secim, p.id, p.grup)).toList();
    final hedef = komutHedefi(_secim);
    return Material(
      elevation: 8,
      child: SafeArea(
        top: false,
        child: Padding(
          padding: const EdgeInsets.fromLTRB(16, 4, 8, 8),
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
            Row(children: [
              Expanded(
                child: Text(
                  tr('Seçilen ({n} bilgisayar): {hedef}', {'n': secilen.length, 'hedef': hedefMetni(hedef)}),
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(fontWeight: FontWeight.bold),
                ),
              ),
              IconButton(tooltip: tr('Seçimi temizle'), onPressed: () => setState(() => _secim = {}), icon: const Icon(Icons.close)),
            ]),
            if (hedef is List) EskiSurumNotu(pcs: secilen.map(HedefPc.canli)),
            _actions(hedef, secilen),
          ]),
        ),
      ),
    );
  }

  Future<void> _send(Object? hedef, Map<String, dynamic> komut, String label) async {
    final ok = await run(context, () => widget.okul.command(komut),
        done: tr('{komut} gönderildi ({hedef})', {
          'komut': label,
          'hedef': hedefMetni(hedef),
        }));
    if (ok) {
      // Bilgisayarlar birkaç saniyede uygular ve durumlarını yazar.
      Future.delayed(const Duration(seconds: 5), _load);
      Future.delayed(const Duration(seconds: 12), _load);
    }
  }

  Future<void> _message(Object? hedef) async {
    final title = TextEditingController(text: tr('Duyuru'));
    final body = TextEditingController();
    final ok = await showDialog<bool>(
      context: context,
      builder: (c) => AlertDialog(
        title: Text(tr('Mesaj gönder')),
        content: Column(mainAxisSize: MainAxisSize.min, children: [
          TextField(controller: title, decoration: InputDecoration(labelText: tr('Başlık'))),
          TextField(controller: body, decoration: InputDecoration(labelText: tr('Mesaj')), maxLines: 4, autofocus: true),
        ]),
        actions: [
          TextButton(onPressed: () => Navigator.pop(c, false), child: Text(tr('Vazgeç'))),
          FilledButton(onPressed: () => Navigator.pop(c, true), child: Text(tr('Gönder'))),
        ],
      ),
    );
    if (ok != true || body.text.trim().isEmpty) return;
    await _send(hedef, {'tur': 'mesaj', 'grup': hedef, 'baslik': title.text.trim(), 'metin': body.text.trim()}, tr('Mesaj'));
  }

  Future<void> _power(Object? hedef, String islem, String label) async {
    final body = switch (hedef) {
      null => tr('Tüm açık bilgisayarlar için "{komut}" gönderilsin mi?', {'komut': label}),
      List<String> _ => tr('Seçilen açık bilgisayarlar için "{komut}" gönderilsin mi? ({hedef})', {'komut': label, 'hedef': hedefMetni(hedef)}),
      _ => tr('Bu sınıftaki açık bilgisayarlar için "{komut}" gönderilsin mi?', {'komut': label}),
    };
    if (!await confirm(context, label, body, ok: label)) {
      return;
    }
    await _send(hedef, {'tur': 'guc', 'grup': hedef, 'islem': islem}, label);
  }

  Future<void> _wake(List<Bilgisayar> pcs) async {
    final macs = {for (final p in [...pcs.where((p) => !p.online), ...pcs]) ...p.macs}.toList(); // yeni kapanan bir süre açık görünür: önce kapalılar, sonra hepsi
    if (macs.isEmpty) {
      toast(context, tr('Kapalı bilgisayar yok ya da ağ kartı bilgisi bilinmiyor.'));
      return;
    }
    await _send(null, {'tur': 'uyandir', 'macs': macs}, tr('Uyandırma'));
  }

  Future<void> _otomatik(Object? hedef, List<Bilgisayar> pcs) async {
    final komut = await otomatikGirisSor(context, pcs);
    if (komut == null || !mounted) return;
    final ayar = komut['ayar'] as Map;
    await _send(hedef, komut, (ayar['hesap'] as String).isEmpty ? tr('Otomatik girişi kapatma') : tr('Otomatik giriş'));
  }

  Future<void> _uygulama(Object? hedef, List<Bilgisayar> pcs) async {
    final komut = await Navigator.push<Map<String, dynamic>>(context, MaterialPageRoute(builder: (_) => UygulamaKaldirPage(pcs: pcs)));
    if (komut == null || !mounted) return;
    await _send(hedef, komut, tr('Uygulama kaldırma'));
  }

  void _play(Object? hedef, List<Bilgisayar> pcs) {
    Navigator.push(context,
        MaterialPageRoute<void>(builder: (_) => OynatPage(okul: widget.okul, hedef: hedef, pcs: pcs, baslik: hedefMetni(hedef))));
  }

  /// Dosya hedefi (boş: tüm bilgisayarlar). Grupsuzların sınıf adı olmadığı için bilgisayarları tek tek yazılır.
  List<String> _dosyaHedefi(Object? hedef, List<Bilgisayar> pcs) {
    if (hedef == null) return [];
    return [
      for (final h in hedef is List<String> ? hedef : ['$hedef'])
        if (h.isNotEmpty) h else ...pcs.where((p) => p.grup.trim().isEmpty).map((p) => HedefPc.canli(p).hedef),
    ];
  }

  Widget _actions(Object? hedef, List<Bilgisayar> pcs) {
    return Wrap(spacing: 8, runSpacing: 8, children: [
      FilledButton.icon(
        onPressed: () => _send(hedef, {'tur': 'kilitle', 'grup': hedef}, tr('Kilitle')),
        icon: const Icon(Icons.lock_outline),
        label: Text(tr('Kilitle')),
      ),
      FilledButton.tonalIcon(
        onPressed: () => _send(hedef, {'tur': 'kilidi_ac', 'grup': hedef}, tr('Kilidi aç')),
        icon: const Icon(Icons.lock_open),
        label: Text(tr('Kilidi aç')),
      ),
      if (!admin && hedef != null)
        OutlinedButton.icon(
          onPressed: () => Navigator.push(context, MaterialPageRoute<void>(builder: (_) => DosyaGonderPage(okul: widget.okul, hedefler: _dosyaHedefi(hedef, pcs)))),
          icon: const Icon(Icons.upload_file),
          label: Text(tr('Dosya gönder')),
        ),
      if (admin || hedef != null)
        OutlinedButton.icon(
          onPressed: () => _play(hedef, pcs),
          icon: const Icon(Icons.play_circle_outline),
          label: Text(tr('Oynat')),
        ),
      if (admin)
        PopupMenuButton<String>(
          tooltip: tr('Diğer'),
          onSelected: (v) {
            switch (v) {
              case 'mesaj':
                _message(hedef);
              case 'zil':
                _send(hedef, {'tur': 'zil', 'grup': hedef}, tr('Zil'));
              case 'kapat':
                _power(hedef, 'Shutdown', tr('Kapat'));
              case 'yeniden':
                _power(hedef, 'Restart', tr('Yeniden başlat'));
              case 'oturum':
                _power(hedef, 'Logoff', tr('Oturumu kapat'));
              case 'uyandir':
                _wake(pcs);
              case 'otomatik':
                _otomatik(hedef, pcs);
              case 'uygulama':
                _uygulama(hedef, pcs);
              case 'dosya':
                Navigator.push(context, MaterialPageRoute<void>(builder: (_) => DosyaGonderPage(okul: widget.okul, hedefler: _dosyaHedefi(hedef, pcs))));
            }
          },
          itemBuilder: (_) => [
            PopupMenuItem(value: 'mesaj', child: ListTile(leading: const Icon(Icons.message_outlined), title: Text(tr('Mesaj gönder')))),
            PopupMenuItem(value: 'dosya', child: ListTile(leading: const Icon(Icons.upload_file), title: Text(tr('Dosya gönder')))),
            PopupMenuItem(value: 'zil', child: ListTile(leading: const Icon(Icons.notifications_active_outlined), title: Text(tr('Zil çal')))),
            PopupMenuItem(value: 'uyandir', child: ListTile(leading: const Icon(Icons.alarm), title: Text(tr('Kapalıları uyandır')))),
            PopupMenuItem(value: 'otomatik', child: ListTile(leading: const Icon(Icons.key), title: Text(tr('Otomatik giriş')))),
            PopupMenuItem(value: 'uygulama', child: ListTile(leading: const Icon(Icons.cleaning_services_outlined), title: Text(tr('Uygulamaları kaldır')))),
            PopupMenuItem(value: 'kapat', child: ListTile(leading: const Icon(Icons.power_settings_new), title: Text(tr('Kapat')))),
            PopupMenuItem(value: 'yeniden', child: ListTile(leading: const Icon(Icons.restart_alt), title: Text(tr('Yeniden başlat')))),
            PopupMenuItem(value: 'oturum', child: ListTile(leading: const Icon(Icons.logout), title: Text(tr('Oturumu kapat')))),
          ],
          child: const Padding(padding: EdgeInsets.all(8), child: Icon(Icons.more_horiz)),
        ),
    ]);
  }

  Widget _card(String title, String? grup, List<Bilgisayar> pcs, {bool expanded = false}) {
    final on = pcs.where((p) => p.online).toList();
    final locked = on.where((p) => p.kilitli).length;
    return Card(
      margin: const EdgeInsets.fromLTRB(12, 6, 12, 6),
      child: ExpansionTile(
        initiallyExpanded: expanded,
        leading: grup == null
            ? const Icon(Icons.domain)
            : Checkbox(semanticLabel: title, value: _secim.contains(grup), onChanged: (v) => _sec(grup, v)),
        title: Text(title, style: const TextStyle(fontWeight: FontWeight.bold)),
        subtitle: Text(tr('{acik}/{toplam} açık · {kilitli} kilitli · {acikkilit} açık kilit', {
          'acik': on.length,
          'toplam': pcs.length,
          'kilitli': locked,
          'acikkilit': on.length - locked,
        })),
        childrenPadding: const EdgeInsets.fromLTRB(16, 0, 16, 12),
        expandedCrossAxisAlignment: CrossAxisAlignment.start,
        children: [
          _actions(grup, pcs),
          const SizedBox(height: 8),
          for (final p in pcs)
            ListTile(
              dense: true,
              contentPadding: EdgeInsets.zero,
              leading: Icon(
                !p.online ? Icons.desktop_access_disabled_outlined : (p.kilitli ? Icons.lock : Icons.lock_open),
                color: !p.online ? Colors.grey : (p.kilitli ? Colors.red : Colors.green),
              ),
              title: Text(p.ad),
              subtitle: Text(!p.online
                  ? tr('Kapalı / çevrimdışı')
                  : (p.kilitli ? tr('Kilitli') : (p.acan == null ? tr('Açık') : tr('Açık — {acan}', {'acan': p.acan})))),
              // Sınıfı seçiliyse bilgisayar zaten seçimdedir.
              trailing: Checkbox(
                semanticLabel: p.ad,
                value: kapsar(_secim, p.id, p.grup),
                onChanged: _secim.contains(admin ? p.grup : p.grup.trim()) ? null : (v) => _sec(HedefPc.canli(p).hedef, v),
              ),
            ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    super.build(context);
    final pcs = _pcs;
    if (pcs == null) {
      return Center(child: _error == null ? const CircularProgressIndicator() : Text(_error!, textAlign: TextAlign.center));
    }
    final groups = <String, List<Bilgisayar>>{};
    for (final p in pcs) {
      if (!_gorunur(p)) continue;
      groups.putIfAbsent(admin ? p.grup : p.grup.trim(), () => []).add(p);
    }
    final names = groups.keys.toList()..sort((a, b) => a.isEmpty ? 1 : (b.isEmpty ? -1 : a.toLowerCase().compareTo(b.toLowerCase())));
    final liste = RefreshIndicator(
      onRefresh: _load,
      child: ListView(
        padding: const EdgeInsets.only(bottom: 24),
        children: [
          if (_error != null) Padding(padding: const EdgeInsets.all(12), child: Text(_error!, style: const TextStyle(color: Colors.red))),
          if (names.isNotEmpty)
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
              child: Text(
                admin
                    ? tr('Sınıfları ve bilgisayarları ayrı ayrı işaretleyip birlikte yönetebilirsiniz.')
                    : tr('Bir sınıfı ya da istediğiniz bilgisayarları işaretleyip birlikte yönetebilirsiniz.'),
                style: Theme.of(context).textTheme.bodySmall,
              ),
            ),
          if (pcs.isEmpty)
            Padding(
              padding: const EdgeInsets.all(24),
              child: Text(
                tr('Henüz bilgisayar yok. Öğrenci bilgisayarları yönetim panelinden mobil köprü bilgisini aldıktan '
                    '(panel bir kez açıkken) sonra burada görünür. KilitX 1.10 ve sonrası gerekir.'),
                textAlign: TextAlign.center,
              ),
            ),
          if (!admin && pcs.isNotEmpty && names.isEmpty)
            Card(
              margin: const EdgeInsets.all(12),
              child: Padding(
                padding: const EdgeInsets.all(16),
                child: Text(
                  tr('Henüz giriş yaptığınız bir sınıf yok.\n\n'
                      'Sınıftaki tahtanın kilidini kodunuzla açın ya da kilit ekranında "Kilidi Aç" düğmesine basıp '
                      'açılan QR kodu "Tahtayı okut" ile okutun. O sınıf bugün boyunca burada görünür; kilitleyip '
                      'açabilir ve o sınıfa dosya gönderebilirsiniz.'),
                ),
              ),
            ),
          if (admin && pcs.isNotEmpty) _card(tr('Tüm bilgisayarlar'), null, pcs, expanded: names.length <= 1),
          for (final g in names)
            if (!admin || names.length > 1 || g.isNotEmpty) _card(g.isEmpty ? tr('Grupsuz') : g, g, groups[g]!, expanded: !admin && names.length == 1),
          Padding(
            padding: const EdgeInsets.all(16),
            child: Text(
              [
                tr('Komutlar yalnızca açık ve internete bağlı bilgisayarlara ulaşır (birkaç dakika içinde). '
                    'Kapalı bilgisayarlar sonraki açılışta eski komutu uygulamaz.'),
                if (!admin)
                  tr('Öğretmen anahtarıyla yalnızca bugün kodunuzu girdiğiniz ya da QR kodunu okuttuğunuz tahtaların sınıfları görünür.'),
              ].join(' '),
              style: Theme.of(context).textTheme.bodySmall,
            ),
          ),
        ],
      ),
    );
    return Column(children: [Expanded(child: liste), if (_secim.isNotEmpty) _secimCubugu(pcs)]);
  }
}

// ---------------------------------------------------------------- Duyuru, bildirim ve medya hedefi

String groupsText(dynamic groups) {
  final g = (groups as List?)?.map((e) => e.toString()).toList() ?? [];
  return g.isEmpty ? tr('Tüm sınıflar') : g.map(hedefAdi).join(', ');
}

// ---------------------------------------------------------------- Duyurular

class DuyurularView extends StatelessWidget {
  const DuyurularView({super.key, required this.ctx});
  final AdminCtx ctx;

  Future<void> _add(BuildContext context) async {
    final r = await Navigator.push<Map<String, dynamic>>(
      context,
      MaterialPageRoute(builder: (_) => DuyuruForm(groups: ctx.allGroups, pcs: ctx.allPcs)),
    );
    if (r == null || !context.mounted) return;
    await ctx.change(context, {'tur': 'duyuru_ekle', 'duyuru': r});
  }

  @override
  Widget build(BuildContext context) {
    final items = ctx.list('duyurular').cast<Map>().toList()..sort((a, b) => '${b['start']}'.compareTo('${a['start']}'));
    return Scaffold(
      floatingActionButton: FloatingActionButton.extended(
        heroTag: 'duyuru',
        onPressed: () => _add(context),
        icon: const Icon(Icons.add),
        label: Text(tr('Duyuru')),
      ),
      body: ListView(padding: const EdgeInsets.only(bottom: 96), children: [
        if (ctx.state == null) const NoStateCard(),
        PendingNote(ctx: ctx),
        if (ctx.state != null && items.isEmpty) Padding(padding: const EdgeInsets.all(24), child: Text(tr('Duyuru yok.'))),
        for (final a in items)
          Card(
            margin: const EdgeInsets.fromLTRB(12, 6, 12, 6),
            child: ListTile(
              title: Text('${a['title']}'),
              subtitle: Text('${a['summary']}\n${showDate('${a['start']}')} – ${showDate('${a['end']}')} · ${groupsText(a['groups'])}'),
              isThreeLine: true,
              trailing: IconButton(
                icon: const Icon(Icons.delete_outline),
                onPressed: () async {
                  if (await confirm(context, tr('Duyuruyu sil'), tr('"{baslik}" silinsin mi?', {'baslik': a['title']}), ok: tr('Sil')) &&
                      context.mounted) {
                    await ctx.change(context, {'tur': 'duyuru_sil', 'no': a['id']}, done: tr('Duyuru silindi'));
                  }
                },
              ),
            ),
          ),
      ]),
    );
  }
}

class DuyuruForm extends StatefulWidget {
  const DuyuruForm({super.key, required this.groups, required this.pcs});
  final List<String> groups;
  final List<HedefPc> pcs;

  @override
  State<DuyuruForm> createState() => _DuyuruFormState();
}

class _DuyuruFormState extends State<DuyuruForm> {
  final _title = TextEditingController();
  final _summary = TextEditingController();
  final _body = TextEditingController();
  DateTime _end = DateTime.now().add(const Duration(days: 7));
  Set<String> _groups = {};

  void _save() {
    if (_title.text.trim().isEmpty) {
      toast(context, tr('Başlık yazın'));
      return;
    }
    Navigator.pop(context, {
      'id': newItemId(),
      'title': _title.text.trim(),
      'summary': _summary.text.trim(),
      'body': _body.text.trim(),
      'start': dateTimeStr(DateTime.now()),
      'end': dateStr(_end),
      'groups': _groups.toList()..sort(),
    });
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: Text(tr('Yeni duyuru')), actions: [TextButton(onPressed: _save, child: Text(tr('Gönder')))]),
      body: ListView(padding: const EdgeInsets.all(16), children: [
        TextField(controller: _title, decoration: InputDecoration(labelText: tr('Başlık'))),
        TextField(controller: _summary, decoration: InputDecoration(labelText: tr('Kısa özet (kilit ekranında)'))),
        TextField(controller: _body, decoration: InputDecoration(labelText: tr('Ayrıntı')), maxLines: 5),
        const SizedBox(height: 12),
        DatePickTile(label: tr('Bitiş tarihi'), value: _end, onChanged: (d) => setState(() => _end = d)),
        HedefSecici(gruplar: widget.groups, pcs: widget.pcs, secili: _groups, onChanged: (g) => setState(() => _groups = g)),
      ]),
    );
  }
}

class DatePickTile extends StatelessWidget {
  const DatePickTile({super.key, required this.label, required this.value, required this.onChanged});
  final String label;
  final DateTime value;
  final ValueChanged<DateTime> onChanged;

  @override
  Widget build(BuildContext context) {
    return ListTile(
      contentPadding: EdgeInsets.zero,
      leading: const Icon(Icons.event),
      title: Text(label),
      subtitle: Text(showDate(dateStr(value))),
      onTap: () async {
        final now = DateTime.now();
        final d = await showDatePicker(context: context, initialDate: value, firstDate: now, lastDate: now.add(const Duration(days: 730)));
        if (d != null) onChanged(d);
      },
    );
  }
}

// ---------------------------------------------------------------- Bildirimler

class BildirimlerView extends StatelessWidget {
  const BildirimlerView({super.key, required this.ctx});
  final AdminCtx ctx;

  Future<void> _add(BuildContext context) async {
    final r = await Navigator.push<Map<String, dynamic>>(
      context,
      MaterialPageRoute(builder: (_) => BildirimForm(groups: ctx.allGroups, pcs: ctx.allPcs)),
    );
    if (r == null || !context.mounted) return;
    await ctx.change(context, {'tur': 'bildirim_ekle', 'bildirim': r});
  }

  @override
  Widget build(BuildContext context) {
    final items = ctx.list('bildirimler').cast<Map>().toList();
    final acks = (ctx.state?['onaylar'] as Map?) ?? const {};
    return Scaffold(
      floatingActionButton: FloatingActionButton.extended(
        heroTag: 'bildirim',
        onPressed: () => _add(context),
        icon: const Icon(Icons.add),
        label: Text(tr('Bildirim')),
      ),
      body: ListView(padding: const EdgeInsets.only(bottom: 96), children: [
        if (ctx.state == null) const NoStateCard(),
        PendingNote(ctx: ctx),
        if (ctx.state != null && items.isEmpty) Padding(padding: const EdgeInsets.all(24), child: Text(tr('Bildirim yok.'))),
        for (final n in items)
          Card(
            margin: const EdgeInsets.fromLTRB(12, 6, 12, 6),
            child: ListTile(
              title: Text('${n['title']}'),
              subtitle: Text([
                '${n['body']}',
                tr('Bitiş {tarih} · {siniflar}', {'tarih': showDate('${n['end']}'), 'siniflar': groupsText(n['groups'])}),
                if (n['require_approval'] == true) tr('Onaylayan: {n}', {'n': (acks['${n['id']}'] as List?)?.length ?? 0}),
              ].join('\n')),
              isThreeLine: true,
              trailing: IconButton(
                icon: const Icon(Icons.delete_outline),
                onPressed: () async {
                  if (await confirm(context, tr('Bildirimi sil'), tr('"{baslik}" silinsin mi?', {'baslik': n['title']}), ok: tr('Sil')) &&
                      context.mounted) {
                    await ctx.change(context, {'tur': 'bildirim_sil', 'no': n['id']}, done: tr('Bildirim silindi'));
                  }
                },
              ),
            ),
          ),
      ]),
    );
  }
}

class BildirimForm extends StatefulWidget {
  const BildirimForm({super.key, required this.groups, required this.pcs});
  final List<String> groups;
  final List<HedefPc> pcs;

  @override
  State<BildirimForm> createState() => _BildirimFormState();
}

class _BildirimFormState extends State<BildirimForm> {
  final _title = TextEditingController();
  final _body = TextEditingController();
  DateTime _end = DateTime.now().add(const Duration(days: 7));
  String _size = 'Small';
  bool _approval = false;
  Set<String> _groups = {};

  void _save() {
    if (_title.text.trim().isEmpty) {
      toast(context, tr('Başlık yazın'));
      return;
    }
    Navigator.pop(context, {
      'id': newItemId(),
      'title': _title.text.trim(),
      'body': _body.text.trim(),
      'end': dateStr(_end),
      'size': _size,
      'require_approval': _approval,
      'groups': _groups.toList()..sort(),
    });
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: Text(tr('Yeni bildirim')), actions: [TextButton(onPressed: _save, child: Text(tr('Gönder')))]),
      body: ListView(padding: const EdgeInsets.all(16), children: [
        Text(tr('Bildirim, kilit açıkken öğrenci ekranında pencere olarak açılır.')),
        TextField(controller: _title, decoration: InputDecoration(labelText: tr('Başlık'))),
        TextField(controller: _body, decoration: InputDecoration(labelText: tr('Metin')), maxLines: 5),
        const SizedBox(height: 12),
        DatePickTile(label: tr('Bitiş tarihi'), value: _end, onChanged: (d) => setState(() => _end = d)),
        DropdownButtonFormField<String>(
          value: _size,
          decoration: InputDecoration(labelText: tr('Pencere boyutu')),
          items: [
            DropdownMenuItem(value: 'Small', child: Text(tr('Küçük (800x600)'))),
            DropdownMenuItem(value: 'Medium', child: Text(tr('Orta (1024x768)'))),
            DropdownMenuItem(value: 'Full', child: Text(tr('Tam ekran'))),
          ],
          onChanged: (v) => setState(() => _size = v ?? 'Small'),
        ),
        SwitchListTile(
          contentPadding: EdgeInsets.zero,
          title: Text(tr('Onay istensin')),
          subtitle: Text(tr('"Okudum" düğmesine basılmalı; onaylar panelde görünür')),
          value: _approval,
          onChanged: (v) => setState(() => _approval = v),
        ),
        HedefSecici(gruplar: widget.groups, pcs: widget.pcs, secili: _groups, onChanged: (g) => setState(() => _groups = g)),
      ]),
    );
  }
}

// ---------------------------------------------------------------- Medya

const _imageExt = ['png', 'jpg', 'jpeg', 'gif', 'bmp', 'webp'];
const _videoExt = ['mp4', 'm4v', 'webm', 'mkv', 'avi', 'mov', 'mpg', 'mpeg', 'wmv', 'ogv', 'flv'];

class MedyaView extends StatelessWidget {
  const MedyaView({super.key, required this.ctx});
  final AdminCtx ctx;

  Future<void> _add(BuildContext context) async {
    // Galeriden resim ya da video (Android, iPhone ve web'de aynı); dosya olduğu gibi yüklenir.
    final f = await ImagePicker().pickMedia(requestFullMetadata: false);
    if (f == null || !context.mounted) return;
    final size = await f.length();
    if (!context.mounted) return;
    if (size > maxUpload) {
      toast(context, tr('Dosya en fazla 25 MB olabilir ({boyut} MB)', {'boyut': (size / 1048576).toStringAsFixed(1)}));
      return;
    }
    final data = await f.readAsBytes();
    if (!context.mounted) return;
    final ext = f.name.contains('.') ? f.name.split('.').last.toLowerCase() : '';
    final video = _videoExt.contains(ext);
    if (!video && !_imageExt.contains(ext)) {
      toast(context, tr('Desteklenmeyen dosya türü'));
      return;
    }
    final opts = await showDialog<(int, Set<String>)>(
      context: context,
      builder: (_) => MedyaDialog(name: f.name, video: video, groups: ctx.allGroups, pcs: ctx.allPcs),
    );
    if (opts == null || !context.mounted) return;
    final progress = ValueNotifier<double>(0);
    showDialog<void>(
      context: context,
      barrierDismissible: false,
      builder: (_) => AlertDialog(
        title: Text(tr('Yükleniyor')),
        content: ValueListenableBuilder<double>(
          valueListenable: progress,
          builder: (_, v, __) => Column(mainAxisSize: MainAxisSize.min, children: [
            LinearProgressIndicator(value: v),
            const SizedBox(height: 8),
            Text('%${(v * 100).round()}'),
          ]),
        ),
      ),
    );
    try {
      final upload = await ctx.okul.upload(data, (v) => progress.value = v);
      final medya = {
        'id': newItemId(),
        'file': '',
        'title': f.name,
        'kind': video ? 'Video' : 'Image',
        'size': data.length,
        'seconds': opts.$1,
        'groups': opts.$2.toList()..sort(),
        'enabled': true,
      };
      if (context.mounted) Navigator.pop(context);
      if (context.mounted) {
        await ctx.change(context, {
          'tur': 'medya_ekle',
          'medya': medya,
          'yukleme': upload,
          'parca': (data.length + partSize - 1) ~/ partSize,
          'ozet': sha256Hex(data),
        }, done: tr('Yüklendi. Açık bilgisayarlar birkaç dakika içinde indirip kilit ekranında gösterir.'));
      }
    } catch (e) {
      if (context.mounted) {
        Navigator.pop(context);
        toast(context, tr('Yüklenemedi: {hata}', {'hata': e}));
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final items = ctx.list('medya').cast<Map>().toList();
    final show = (ctx.state?['ayarlar'] as Map?)?['show_media'] != false;
    return Scaffold(
      floatingActionButton: FloatingActionButton.extended(
        heroTag: 'medya',
        onPressed: ctx.state == null ? null : () => _add(context),
        icon: const Icon(Icons.upload_file),
        label: Text(tr('Resim / video')),
      ),
      body: ListView(padding: const EdgeInsets.only(bottom: 96), children: [
        if (ctx.state == null) const NoStateCard(),
        PendingNote(ctx: ctx),
        if (!show && ctx.state != null)
          Padding(
            padding: const EdgeInsets.all(16),
            child: Text(tr('Kilit ekranında medya gösterimi kapalı (Ayarlar → Genel ayarlar).')),
          ),
        if (ctx.state != null && items.isEmpty) Padding(padding: const EdgeInsets.all(24), child: Text(tr('Kilit ekranı medyası yok.'))),
        for (final m in items)
          Card(
            margin: const EdgeInsets.fromLTRB(12, 6, 12, 6),
            child: ListTile(
              leading: Icon(m['kind'] == 'Video' ? Icons.movie_outlined : Icons.image_outlined),
              title: Text('${m['title']}'),
              subtitle: Text([
                '${((m['size'] as num? ?? 0) / 1048576).toStringAsFixed(1)} MB',
                if (m['kind'] != 'Video') tr('{n} sn', {'n': m['seconds']}),
                groupsText(m['groups']),
                if (m['bekliyor'] == true) tr('panele bekliyor'),
              ].join(' · ')),
              trailing: Row(mainAxisSize: MainAxisSize.min, children: [
                Switch(
                  value: m['enabled'] != false,
                  onChanged: (v) => ctx.change(context, {'tur': 'medya_duzenle', 'no': m['id'], 'etkin': v, 'sure': null, 'gruplar': null}),
                ),
                IconButton(
                  icon: const Icon(Icons.delete_outline),
                  onPressed: () async {
                    if (await confirm(context, tr('Medyayı sil'), tr('"{baslik}" silinsin mi?', {'baslik': m['title']}), ok: tr('Sil')) &&
                        context.mounted) {
                      await ctx.change(context, {'tur': 'medya_sil', 'no': m['id']}, done: tr('Silindi'));
                    }
                  },
                ),
              ]),
            ),
          ),
      ]),
    );
  }
}

class MedyaDialog extends StatefulWidget {
  const MedyaDialog({super.key, required this.name, required this.video, required this.groups, required this.pcs});
  final String name;
  final bool video;
  final List<String> groups;
  final List<HedefPc> pcs;

  @override
  State<MedyaDialog> createState() => _MedyaDialogState();
}

class _MedyaDialogState extends State<MedyaDialog> {
  int _secs = 10;
  Set<String> _groups = {};

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: Text(widget.name),
      content: SingleChildScrollView(
        child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
          if (!widget.video) ...[
            Text(tr('Ekranda kalma süresi: {n} sn', {'n': _secs})),
            Slider(value: _secs.toDouble(), min: 3, max: 120, divisions: 39, onChanged: (v) => setState(() => _secs = v.round())),
          ],
          if (widget.video) Text(tr('Video sonuna kadar oynatılır.')),
          const SizedBox(height: 8),
          HedefSecici(gruplar: widget.groups, pcs: widget.pcs, secili: _groups, onChanged: (g) => setState(() => _groups = g)),
        ]),
      ),
      actions: [
        TextButton(onPressed: () => Navigator.pop(context), child: Text(tr('Vazgeç'))),
        FilledButton(onPressed: () => Navigator.pop(context, (_secs, _groups)), child: Text(tr('Yükle'))),
      ],
    );
  }
}

// ---------------------------------------------------------------- Ayarlar

class AyarlarView extends StatelessWidget {
  const AyarlarView({super.key, required this.ctx});
  final AdminCtx ctx;

  void _open(BuildContext context, Widget page) => Navigator.push(context, MaterialPageRoute<void>(builder: (_) => page));

  @override
  Widget build(BuildContext context) {
    final st = ctx.state;
    if (st == null) return ListView(children: const [NoStateCard()]);
    return ListView(children: [
      PendingNote(ctx: ctx),
      ListTile(
        leading: const Icon(Icons.school_outlined),
        title: Text(tr('Okul bilgileri')),
        subtitle: Text('${(st['okul_bilgi'] as Map?)?['name'] ?? ''}'),
        onTap: () => _open(context, OkulForm(ctx: ctx)),
      ),
      ListTile(
        leading: const Icon(Icons.schedule),
        title: Text(tr('Ders saatleri')),
        subtitle: Text((st['gun_dersleri'] as Map?)?.isNotEmpty == true
            ? tr('{n} ders, {g} güne özel program', {'n': ctx.list('dersler').length, 'g': (st['gun_dersleri'] as Map).length})
            : tr('{n} ders', {'n': ctx.list('dersler').length})),
        onTap: () => _open(context, DerslerForm(ctx: ctx)),
      ),
      ListTile(
        leading: const Icon(Icons.tune),
        title: Text(tr('Genel ayarlar')),
        subtitle: Text(tr('Kilit, zil, kapanma saatleri, kilit ekranı')),
        onTap: () => _open(context, GenelAyarlarForm(ctx: ctx)),
      ),
      ListTile(
        leading: const Icon(Icons.groups_outlined),
        title: Text(tr('Gruplar (sınıflar)')),
        subtitle: Text(ctx.list('gruplar').join(', ')),
        onTap: () => _open(context, GruplarForm(ctx: ctx)),
      ),
      Padding(
        padding: const EdgeInsets.all(16),
        child: Text(
          tr(
              'Yönetim paneli son durumu: {surum} sürümü. Uzak masaüstü, dosya gönderme, Drive ve '
              'güncelleme gibi işlemler yalnızca yönetim panelinden yapılır.',
              {'surum': st['panel'] ?? ''}),
          style: Theme.of(context).textTheme.bodySmall,
        ),
      ),
    ]);
  }
}

class OkulForm extends StatefulWidget {
  const OkulForm({super.key, required this.ctx});
  final AdminCtx ctx;

  @override
  State<OkulForm> createState() => _OkulFormState();
}

class _OkulFormState extends State<OkulForm> {
  /// Alan anahtarı (kayıttaki ad) -> etiket.
  static Map<String, String> get fields => {
        'name': tr('Okul adı'),
        'il': tr('İl'),
        'ilce': tr('İlçe'),
        'adres': tr('Adres'),
        'telefon': tr('Telefon'),
        'faks': tr('Faks'),
      };
  late final Map<String, TextEditingController> _c;

  @override
  void initState() {
    super.initState();
    final o = (widget.ctx.state?['okul_bilgi'] as Map?) ?? {};
    _c = {for (final k in fields.keys) k: TextEditingController(text: '${o[k] ?? ''}')};
  }

  Future<void> _save() async {
    final okul = {for (final e in _c.entries) e.key: e.value.text.trim()};
    if (await widget.ctx.change(context, {'tur': 'okul', 'okul': okul}) && mounted) Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: Text(tr('Okul bilgileri')), actions: [TextButton(onPressed: _save, child: Text(tr('Kaydet')))]),
      body: ListView(padding: const EdgeInsets.all(16), children: [
        for (final e in fields.entries)
          TextField(controller: _c[e.key], decoration: InputDecoration(labelText: e.value), maxLines: e.key == 'adres' ? 3 : 1),
      ]),
    );
  }
}

/// Gün adları, pazartesiden başlayarak (gün numarası 1 … 7).
List<String> gunAdlari() =>
    [tr('Pazartesi'), tr('Salı'), tr('Çarşamba'), tr('Perşembe'), tr('Cuma'), tr('Cumartesi'), tr('Pazar')];

typedef Ders = (int, int);

/// Ders saatleri: genel program ve isteğe bağlı olarak günlere özel programlar (panelde Okul Bilgileri →
/// Ders Saatleri ile aynı). Kendi programı olmayan günde genel program geçerlidir; boş liste o gün ders yok demektir.
class DerslerForm extends StatefulWidget {
  const DerslerForm({super.key, required this.ctx});
  final AdminCtx ctx;

  @override
  State<DerslerForm> createState() => _DerslerFormState();
}

class _DerslerFormState extends State<DerslerForm> {
  late List<Ders> _genel;
  final Map<int, List<Ders>> _gunler = {};

  /// Düzenlenen gün: 0 genel, 1 Pazartesi … 7 Pazar.
  int _gun = 0;

  /// Panel günlere göre ders saatlerini biliyor mu (eski paneller `gun_dersleri` yazmaz).
  late final bool _destek = widget.ctx.state?['gun_dersleri'] is Map;

  static List<Ders> _oku(Object? v) => ((v as List?) ?? const [])
      .cast<Map>()
      .map((d) => ((d['start_min'] as num).toInt(), (d['end_min'] as num).toInt()))
      .toList();

  static List<Map<String, int>> _yaz(List<Ders> l) => [for (final d in l) {'start_min': d.$1, 'end_min': d.$2}];

  /// Düzenlenen liste; gün genel programı kullanıyorsa `null`.
  List<Ders>? get _l => _gun == 0 ? _genel : _gunler[_gun];

  @override
  void initState() {
    super.initState();
    _genel = _oku(widget.ctx.list('dersler'));
    final g = widget.ctx.state?['gun_dersleri'];
    if (g is Map) {
      for (final e in g.entries) {
        final d = int.tryParse('${e.key}');
        if (d != null && d >= 1 && d <= 7) _gunler[d] = _oku(e.value);
      }
    }
  }

  Future<int?> _pick(int min) async {
    final t = await showTimePicker(
      context: context,
      initialTime: TimeOfDay(hour: min ~/ 60, minute: min % 60),
      builder: (c, child) => MediaQuery(data: MediaQuery.of(c).copyWith(alwaysUse24HourFormat: true), child: child!),
    );
    return t == null ? null : t.hour * 60 + t.minute;
  }

  Future<void> _edit(int? i) async {
    final l = _l;
    if (l == null) return;
    final cur = i == null ? (l.isEmpty ? (510, 550) : (l.last.$2 + 10, l.last.$2 + 50)) : l[i];
    final s = await _pick(cur.$1);
    if (s == null) return;
    final e = await _pick(s >= cur.$2 ? s + 40 : cur.$2);
    if (e == null) return;
    if (e <= s) {
      if (mounted) toast(context, tr('Bitiş başlangıçtan sonra olmalı'));
      return;
    }
    setState(() {
      if (i == null) {
        l.add((s, e));
      } else {
        l[i] = (s, e);
      }
      l.sort((a, b) => a.$1.compareTo(b.$1));
    });
  }

  /// Düzenlenen günün programını başka günlere kopyalar (0: hafta içi tüm günler).
  void _kopyala(int hedef) {
    final l = _l;
    if (l == null) return;
    setState(() {
      for (final d in hedef == 0 ? const [1, 2, 3, 4, 5] : [hedef]) {
        if (d != _gun) _gunler[d] = [...l];
      }
    });
    toast(context, tr('Kopyalandı'));
  }

  Future<void> _save() async {
    final islem = <String, dynamic>{
      'tur': 'ders_saatleri',
      'dersler': _yaz(_genel),
      if (_destek) 'gunler': {for (final e in _gunler.entries) '${e.key}': _yaz(e.value)},
    };
    if (await widget.ctx.change(context, islem) && mounted) Navigator.pop(context);
  }

  List<Widget> _satirlar(List<Ders> l) => [
        for (var i = 0; i < l.length; i++)
          ListTile(
            leading: CircleAvatar(child: Text('${i + 1}')),
            title: Text('${hhmm(l[i].$1)} – ${hhmm(l[i].$2)}'),
            onTap: () => _edit(i),
            trailing: IconButton(icon: const Icon(Icons.delete_outline), onPressed: () => setState(() => l.removeAt(i))),
          ),
      ];

  @override
  Widget build(BuildContext context) {
    final adlar = gunAdlari();
    final l = _l;
    final kucuk = Theme.of(context).textTheme.bodySmall;
    return Scaffold(
      appBar: AppBar(title: Text(tr('Ders saatleri')), actions: [
        if (_gun != 0 && l != null)
          PopupMenuButton<int>(
            tooltip: tr('Diğer günlere kopyala'),
            icon: const Icon(Icons.copy_all),
            onSelected: _kopyala,
            itemBuilder: (_) => [
              for (var d = 1; d <= 7; d++)
                if (d != _gun) PopupMenuItem(value: d, child: Text(adlar[d - 1])),
              const PopupMenuDivider(),
              PopupMenuItem(value: 0, child: Text(tr('Hafta içi tüm günlere'))),
            ],
          ),
        TextButton(onPressed: _save, child: Text(tr('Kaydet'))),
      ]),
      floatingActionButton: l == null ? null : FloatingActionButton(onPressed: () => _edit(null), child: const Icon(Icons.add)),
      body: ListView(padding: const EdgeInsets.only(bottom: 96), children: [
        if (_destek)
          SingleChildScrollView(
            scrollDirection: Axis.horizontal,
            padding: const EdgeInsets.fromLTRB(12, 8, 12, 4),
            child: Row(children: [
              for (var d = 0; d <= 7; d++)
                Padding(
                  padding: const EdgeInsets.only(right: 6),
                  child: ChoiceChip(
                    label: Text(d == 0 ? tr('Genel') : (_gunler.containsKey(d) ? '${adlar[d - 1]} •' : adlar[d - 1])),
                    selected: _gun == d,
                    onSelected: (_) => setState(() => _gun = d),
                  ),
                ),
            ]),
          )
        else
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
            child: Text(tr('Günlere göre ayrı ders saatleri için yönetim panelini güncelleyin.'), style: kucuk),
          ),
        if (_destek && _gun == 0)
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 4, 16, 4),
            child: Text(tr('Genel ders saatleri, kendine özel ders saati olmayan bütün günlerde geçerlidir.'), style: kucuk),
          ),
        if (_gun != 0)
          SwitchListTile(
            title: Text(tr('{gun} günü için ayrı ders saatleri', {'gun': adlar[_gun - 1]})),
            subtitle: Text(l == null
                ? tr('Genel ders saatleri kullanılıyor')
                : tr('Liste boş bırakılırsa o gün ders yok sayılır (zil çalmaz, ders bitiminde kilitlenmez).')),
            value: l != null,
            onChanged: (v) => setState(() {
              if (v) {
                _gunler[_gun] = [..._genel];
              } else {
                _gunler.remove(_gun);
              }
            }),
          ),
        if (l != null) ..._satirlar(l),
      ]),
    );
  }
}

/// Seçilebilen zil melodileri: ayardaki değer -> ad. Hazır melodiler common/src/bell.rs `MELODILER` ile aynıdır;
/// panele yüklenen dosyalar ayarlarla gelir.
Map<String, String> zilMelodileri(Map ayarlar) => {
      'klasik': tr('Klasik okul zili'),
      'ding-dong': tr('Ding dong'),
      'gong': tr('Gong (üç vuruş)'),
      'yukselen': tr('Yükselen çan'),
      'elise': tr('Für Elise (Beethoven)'),
      'nese': tr('Neşeye Övgü (Beethoven)'),
      for (final m in (ayarlar['melodies'] as List?) ?? const [])
        if (m is Map && m['dosya'] is String) 'dosya:${m['dosya']}': '🎵 ${m['ad'] ?? m['dosya']}',
    };

/// Derslere özel melodiler listesinde (sıra: ders, 0'dan) `zil`in (ogrenci, ogretmen, bitis) melodisi; boş: seçilmemiş.
String dersMelodisi(Object? liste, int ders, String zil) {
  final d = liste is List && ders < liste.length ? liste[ders] : null;
  return d is Map ? '${d[zil] ?? ''}' : '';
}

/// Melodisi değişmiş yeni liste (common/src/zil.rs `ders_melodisi_yaz` gibi: sondaki boş dersler saklanmaz).
List<Map<String, dynamic>> dersMelodisiYaz(Object? liste, int ders, String zil, String deger) {
  final yeni = [for (final d in liste is List ? liste : const []) Map<String, dynamic>.from(d is Map ? d : const {})];
  while (yeni.length <= ders) {
    yeni.add({});
  }
  yeni[ders][zil] = deger;
  while (yeni.isNotEmpty && yeni.last.values.every((v) => v == '')) {
    yeni.removeLast();
  }
  return yeni;
}

class GenelAyarlarForm extends StatefulWidget {
  const GenelAyarlarForm({super.key, required this.ctx});
  final AdminCtx ctx;

  @override
  State<GenelAyarlarForm> createState() => _GenelAyarlarFormState();
}

class _GenelAyarlarFormState extends State<GenelAyarlarForm> {
  late Map<String, dynamic> _s;
  late final TextEditingController _msg;
  late final TextEditingController _blocked;

  /// Ayar anahtarı -> etiket.
  static Map<String, String> get switches => {
        'lock_on_start': tr('Bilgisayar açılınca kilitlensin'),
        'lock_at_lesson_end': tr('Her ders bitiminde kilitlensin'),
        'lock_on_usb_removal': tr('USB anahtar çıkarılınca kilitlensin'),
        'disable_task_manager': tr('Kilitliyken Görev Yöneticisi engellensin'),
        'stop_sound_on_lock': tr('Kilitlenince ses veren programlar durdurulsun'),
        'show_lesson_timer': tr('Ders sayacı gösterilsin (kilit açıkken)'),
        'show_clock': tr('Kilit ekranında saat'),
        'show_announcements': tr('Kilit ekranında duyurular'),
        'show_lesson_status': tr('Kilit ekranında ders durumu'),
        'show_media': tr('Kilit ekranında resim / video gösterisi'),
      };

  /// Ziller: (aç / kapat anahtarı, melodi anahtarı, etiket).
  static List<(String, String, String)> get bells => [
        ('bell_at_student_entry', 'melody_student', tr('Öğrenci giriş zili')),
        ('bell_at_lesson_start', 'melody_teacher', tr('Öğretmen giriş zili')),
        ('bell_at_lesson_end', 'melody_end', tr('Ders bitiş zili')),
      ];

  /// Eski panel öğrenci giriş zilini ve melodileri bilmez: orada yalnızca aç / kapat gösterilir.
  bool get _melodili => _s.containsKey('student_entry_minutes');

  /// Her ders için ayrı melodi (eski panel `lesson_melodies` yazmaz: orada gösterilmez).
  Widget _dersMelodileri(Map<String, String> melodiler) {
    final gunler = widget.ctx.state?['gun_dersleri'];
    final sayi = [
      widget.ctx.list('dersler').length,
      if (gunler is Map)
        for (final g in gunler.values)
          if (g is List) g.length,
    ].reduce((a, b) => a > b ? a : b);
    return ExpansionTile(
      title: Text(tr('Her ders için ayrı melodi')),
      subtitle: Text(tr('Seçilmeyen derste yukarıdaki melodi çalar')),
      childrenPadding: const EdgeInsets.symmetric(horizontal: 16),
      expandedCrossAxisAlignment: CrossAxisAlignment.start,
      children: [
        for (var i = 0; i < sayi; i++) ...[
          Padding(padding: const EdgeInsets.only(top: 12), child: Text(tr('{n}. ders', {'n': i + 1}), style: Theme.of(context).textTheme.titleSmall)),
          for (final (zil, etiket) in [
            ('ogrenci', tr('Öğrenci giriş zili')),
            ('ogretmen', tr('Öğretmen giriş zili')),
            ('bitis', tr('Ders bitiş zili')),
          ])
            Row(children: [
              Expanded(child: Text(etiket)),
              const SizedBox(width: 8),
              Expanded(
                child: DropdownButton<String>(
                  key: ValueKey('ders-$i-$zil'),
                  isExpanded: true,
                  value: melodiler.containsKey(dersMelodisi(_s['lesson_melodies'], i, zil)) ? dersMelodisi(_s['lesson_melodies'], i, zil) : '',
                  items: [
                    DropdownMenuItem(value: '', child: Text(tr('Seçilmedi'))),
                    for (final m in melodiler.entries) DropdownMenuItem(value: m.key, child: Text(m.value, overflow: TextOverflow.ellipsis)),
                  ],
                  onChanged: (v) => setState(() => _s['lesson_melodies'] = dersMelodisiYaz(_s['lesson_melodies'], i, zil, v ?? '')),
                ),
              ),
            ]),
        ],
      ],
    );
  }

  List<Widget> _bellTiles() {
    final melodiler = zilMelodileri(_s);
    final once = ((_s['student_entry_minutes'] as num?)?.toInt() ?? 2).clamp(1, 60);
    return [
      ListTile(title: Text(tr('Ders zilleri'))),
      for (final (acik, melodi, etiket) in bells)
        if (_melodili || acik != 'bell_at_student_entry') ...[
          SwitchListTile(title: Text(etiket), value: _s[acik] == true, onChanged: (v) => setState(() => _s[acik] = v)),
          if (_melodili && _s[acik] == true)
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 16),
              child: DropdownButton<String>(
                key: ValueKey(melodi),
                isExpanded: true,
                value: melodiler.containsKey(_s[melodi]) ? _s[melodi] as String : 'klasik',
                items: [for (final m in melodiler.entries) DropdownMenuItem(value: m.key, child: Text(m.value, overflow: TextOverflow.ellipsis))],
                onChanged: (v) => setState(() => _s[melodi] = v),
              ),
            ),
          if (_melodili && acik == 'bell_at_student_entry' && _s[acik] == true) ...[
            Padding(padding: const EdgeInsets.symmetric(horizontal: 16), child: Text(tr('Dersten {n} dakika önce', {'n': once}))),
            Slider(
              value: once.toDouble(),
              min: 1,
              max: 60,
              divisions: 59,
              label: tr('{n} dk', {'n': once}),
              onChanged: (v) => setState(() => _s['student_entry_minutes'] = v.round()),
            ),
          ],
        ],
      if (_s.containsKey('lesson_melodies')) _dersMelodileri(melodiler),
    ];
  }

  /// Eski panellerin kaydettiği ayarlarda bulunmayan, bilgisayarlarda varsayılanı açık olanlar.
  static const _varsayilanAcik = {'stop_sound_on_lock'};

  @override
  void initState() {
    super.initState();
    _s = Map<String, dynamic>.from((widget.ctx.state?['ayarlar'] as Map?) ?? {});
    _msg = TextEditingController(text: '${_s['lock_message'] ?? ''}');
    _blocked = TextEditingController(text: ((_s['blocked_processes'] as List?) ?? []).join('\n'));
  }

  List<Map<String, dynamic>> get _times =>
      ((_s['shutdown_times'] as List?) ?? []).map((e) => Map<String, dynamic>.from(e as Map)).toList();

  Future<void> _save() async {
    _s['lock_message'] = _msg.text.trim();
    _s['blocked_processes'] = _blocked.text.split('\n').map((e) => e.trim()).where((e) => e.isNotEmpty).toList();
    if (await widget.ctx.change(context, {'tur': 'ayarlar', 'ayarlar': _s}) && mounted) Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) {
    final times = _times;
    final idle = (_s['idle_minutes'] as num?)?.toInt() ?? 20;
    final lastDelay = ((_s['last_lesson_shutdown_delay'] as num?)?.toInt() ?? 0).clamp(0, 120);
    return Scaffold(
      appBar: AppBar(title: Text(tr('Genel ayarlar')), actions: [TextButton(onPressed: _save, child: Text(tr('Kaydet')))]),
      body: ListView(padding: const EdgeInsets.all(8), children: [
        for (final e in switches.entries)
          SwitchListTile(title: Text(e.value), value: (_s[e.key] ?? _varsayilanAcik.contains(e.key)) == true, onChanged: (v) => setState(() => _s[e.key] = v)),
        const Divider(),
        ..._bellTiles(),
        const Divider(),
        SwitchListTile(
          title: Text(tr('Kilitliyken kullanılmazsa kapansın')),
          subtitle: Text(tr('{n} dakika sonra', {'n': idle})),
          value: _s['idle_action'] == 'Shutdown',
          onChanged: (v) => setState(() => _s['idle_action'] = v ? 'Shutdown' : 'KeepRunning'),
        ),
        Slider(
          value: idle.clamp(1, 240).toDouble(),
          min: 1,
          max: 240,
          divisions: 239,
          label: tr('{n} dk', {'n': idle}),
          onChanged: (v) => setState(() => _s['idle_minutes'] = v.round()),
        ),
        const Divider(),
        ListTile(title: Text(tr('Günlük kapanma saatleri'))),
        for (var i = 0; i < times.length; i++)
          SwitchListTile(
            title: Text('${two((times[i]['hour'] as num).toInt())}:${two((times[i]['minute'] as num).toInt())}'),
            secondary: IconButton(
              icon: const Icon(Icons.edit_outlined),
              onPressed: () async {
                final t = await showTimePicker(
                  context: context,
                  initialTime: TimeOfDay(hour: (times[i]['hour'] as num).toInt(), minute: (times[i]['minute'] as num).toInt()),
                );
                if (t == null) return;
                setState(() {
                  times[i]['hour'] = t.hour;
                  times[i]['minute'] = t.minute;
                  _s['shutdown_times'] = times;
                });
              },
            ),
            value: times[i]['enabled'] == true,
            onChanged: (v) => setState(() {
              times[i]['enabled'] = v;
              _s['shutdown_times'] = times;
            }),
          ),
        SwitchListTile(
          title: Text(tr('Günün son dersi bitince kapansın')),
          subtitle: Text(lastDelay == 0
              ? tr('Son ders biter bitmez (bilgisayarlar yönetim bağlantısı olmadan da uygular)')
              : tr('Son ders bitiminden {n} dakika sonra', {'n': lastDelay})),
          value: _s['shutdown_after_last_lesson'] == true,
          onChanged: (v) => setState(() => _s['shutdown_after_last_lesson'] = v),
        ),
        if (_s['shutdown_after_last_lesson'] == true)
          Slider(
            value: lastDelay.toDouble(),
            min: 0,
            max: 120,
            divisions: 24,
            label: tr('{n} dk', {'n': lastDelay}),
            onChanged: (v) => setState(() => _s['last_lesson_shutdown_delay'] = v.round()),
          ),
        const Divider(),
        Padding(
          padding: const EdgeInsets.all(8),
          child: TextField(controller: _msg, decoration: InputDecoration(labelText: tr('Kilit ekranı mesajı')), maxLines: 3),
        ),
        Padding(
          padding: const EdgeInsets.all(8),
          child: TextField(
            controller: _blocked,
            decoration: InputDecoration(labelText: tr('Engellenen programlar (her satıra bir tane, ör. steam.exe)')),
            maxLines: 4,
          ),
        ),
      ]),
    );
  }
}

class GruplarForm extends StatefulWidget {
  const GruplarForm({super.key, required this.ctx});
  final AdminCtx ctx;

  @override
  State<GruplarForm> createState() => _GruplarFormState();
}

class _GruplarFormState extends State<GruplarForm> {
  late final TextEditingController _c;

  @override
  void initState() {
    super.initState();
    _c = TextEditingController(text: widget.ctx.list('gruplar').join('\n'));
  }

  Future<void> _save() async {
    final g = _c.text.split('\n').map((e) => e.trim()).where((e) => e.isNotEmpty).toSet().toList()..sort();
    if (await widget.ctx.change(context, {'tur': 'gruplar', 'gruplar': g}) && mounted) Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: Text(tr('Gruplar')), actions: [TextButton(onPressed: _save, child: Text(tr('Kaydet')))]),
      body: ListView(padding: const EdgeInsets.all(16), children: [
        Text(tr('Her satıra bir grup (sınıf) adı. Bilgisayarların gruba atanması yönetim panelinden yapılır.')),
        TextField(controller: _c, maxLines: 12),
      ]),
    );
  }
}

// ---------------------------------------------------------------- Anahtarlar

class AnahtarlarView extends StatelessWidget {
  const AnahtarlarView({super.key, required this.ctx, required this.own});
  final AdminCtx ctx;
  final int own;

  Future<void> _add(BuildContext context) async {
    final name = await showDialog<String>(context: context, builder: (_) => const YeniAnahtarDialog());
    if (name == null || !context.mounted) return;
    final no = newItemId();
    final secret = newSecret();
    // Telefondan yalnızca öğretmen anahtarı eklenir; yönetici anahtarları yönetim panelinden.
    final ok = await ctx.change(
      context,
      {'tur': 'anahtar_ekle', 'no': no, 'ogretmen': name, 'anahtar': secret, 'yonetici': false},
      done: tr('Öğretmen anahtarı oluşturuldu'),
    );
    if (!ok || !context.mounted) return;
    final link = keyUri(name, secret, okul: ctx.okul.sid, no: no, vt: ctx.okul.db.vt);
    await showDialog<void>(
      context: context,
      builder: (c) => AlertDialog(
        title: Text(name),
        content: SingleChildScrollView(
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            Container(
              color: Colors.white,
              padding: const EdgeInsets.only(bottom: 8),
              child: Column(mainAxisSize: MainAxisSize.min, children: [
                SizedBox(width: 240, height: 240, child: QrImageView(data: link, backgroundColor: Colors.white)),
                // Ekran görüntüsü alınırsa da kimin kodu olduğu görünsün.
                Text(name, style: const TextStyle(color: Colors.black, fontSize: 16, fontWeight: FontWeight.bold), textAlign: TextAlign.center),
              ]),
            ),
            const SizedBox(height: 8),
            SelectableText(formatSecret(secret), style: const TextStyle(fontFamily: 'monospace', fontSize: 18, letterSpacing: 2)),
            const SizedBox(height: 8),
            Text(
              tr('Öğretmen bu QR kodu KilitX Mobil ile okutsun. Anahtar, yönetim paneli bir kez açılınca '
                  'bilgisayarlara dağıtılır ve o zaman çalışmaya başlar. Bu kod bir daha gösterilmez.'),
              textAlign: TextAlign.center,
            ),
          ]),
        ),
        actions: [
          TextButton(
            onPressed: () {
              Clipboard.setData(ClipboardData(text: link));
              toast(context, tr('Bağlantı kopyalandı'));
            },
            child: Text(tr('Bağlantıyı kopyala')),
          ),
          FilledButton(onPressed: () => Navigator.pop(c), child: Text(tr('Tamam'))),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final items = ctx.list('anahtarlar').cast<Map>().toList();
    return Scaffold(
      floatingActionButton: FloatingActionButton.extended(
        heroTag: 'anahtar',
        onPressed: ctx.state == null ? null : () => _add(context),
        icon: const Icon(Icons.add),
        label: Text(tr('Öğretmen anahtarı')),
      ),
      body: ListView(padding: const EdgeInsets.only(bottom: 96), children: [
        if (ctx.state == null) const NoStateCard(),
        PendingNote(ctx: ctx),
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 8, 16, 0),
          child: Text(
            tr('Telefondan öğretmen anahtarı eklenip silinebilir. Yönetici anahtarları yalnızca yönetim panelinden eklenir ve silinir.'),
            style: Theme.of(context).textTheme.bodySmall,
          ),
        ),
        for (final k in items)
          ListTile(
            leading: Icon(k['yonetici'] == true ? Icons.admin_panel_settings_outlined : (k['mobil'] == true ? Icons.phone_android : Icons.usb)),
            title: Text(k['no'] == own ? tr('{ad} (bu telefon)', {'ad': k['ad']}) : '${k['ad']}'),
            subtitle: Text([
              '${k['tur']}',
              if ('${k['olusturma']}'.isNotEmpty) '${k['olusturma']}',
              if (k['bekliyor'] == true) tr('panel açılınca etkinleşir'),
            ].join(' · ')),
            // Kendi anahtarı ve yönetici anahtarları telefondan silinmez.
            trailing: k['no'] == own || k['yonetici'] == true
                ? null
                : IconButton(
                    icon: const Icon(Icons.delete_outline),
                    onPressed: () async {
                      if (await confirm(context, tr('Anahtarı sil'),
                              tr('"{ad}" anahtarı silinsin mi? Panel açılınca geçersiz olur.', {'ad': k['ad']}),
                              ok: tr('Sil')) &&
                          context.mounted) {
                        await ctx.change(context, {'tur': 'anahtar_sil', 'no': k['no']},
                            done: tr('Silindi. Yönetim paneli açılınca anahtar tüm bilgisayarlarda geçersiz olur.'));
                      }
                    },
                  ),
          ),
      ]),
    );
  }
}

class YeniAnahtarDialog extends StatefulWidget {
  const YeniAnahtarDialog({super.key});

  @override
  State<YeniAnahtarDialog> createState() => _YeniAnahtarDialogState();
}

class _YeniAnahtarDialogState extends State<YeniAnahtarDialog> {
  final _name = TextEditingController();

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: Text(tr('Yeni öğretmen anahtarı')),
      content: Column(mainAxisSize: MainAxisSize.min, children: [
        TextField(controller: _name, decoration: InputDecoration(labelText: tr('Öğretmen adı')), autofocus: true),
        const SizedBox(height: 8),
        Text(
          tr('Öğretmen anahtarı kilit açma kodu üretir ve sınıfları internetten kilitler / açar. '
              'Yönetici anahtarı yalnızca yönetim panelinden oluşturulur.'),
          style: Theme.of(context).textTheme.bodySmall,
        ),
      ]),
      actions: [
        TextButton(onPressed: () => Navigator.pop(context), child: Text(tr('Vazgeç'))),
        FilledButton(
          onPressed: () {
            if (_name.text.trim().isEmpty) return;
            Navigator.pop(context, _name.text.trim());
          },
          child: Text(tr('Oluştur')),
        ),
      ],
    );
  }
}

// Tahta QR kodu: öğrenci bilgisayarının / akıllı tahtanın kilit ekranındaki ("Kilidi Aç" paneli) QR kod
// okutulunca tahtanın adı, IP ve MAC adresi, sınıfı gelir; telefon kilidi açacak 5 haneli kodu
// gösterir ve (okul bağlantılı anahtarla) o sınıfa dosya gönderir.
//
// Biçim (common/src/tahta.rs ile aynı): labkilit://tahta?ad=..&ip=..&mac=..&g=<sınıf>&c=<kimlik>
//
// Dosya, buluta ortak anahtarla şifreli parçalar hâlinde yüklenir ve "dosya_gonder" değişikliğiyle
// bildirilir: sınıftaki bilgisayarlar doğrudan indirir (~/KilitX/Drive/<sınıf>), yönetim paneli
// açılınca dosyayı sınıfın Google Drive klasörüne de koyar. Öğretmen anahtarı yalnızca giriş yaptığı
// (okuttuğu ya da kodunu girdiği) tahtanın sınıfına, yönetici anahtarı tüm sınıflara gönderebilir.
// Okutulan tahta bugünkü girişlere eklenir (giris.dart).

import 'dart:async';

import 'package:file_selector/file_selector.dart';
import 'package:flutter/material.dart';

import 'bulut.dart';
import 'bulut_sifre.dart';
import 'giris.dart';
import 'hedef.dart';
import 'i18n.dart';
import 'main.dart' show MobileKey;
import 'totp.dart';
import 'yonetim.dart' show leaveRevoked, run, toast;

class Tahta {
  const Tahta({required this.ad, required this.ip, required this.mac, required this.grup, required this.kimlik});
  final String ad;
  final String ip;
  final String mac;

  /// Sınıf (grup); yoksa boş
  final String grup;

  /// Bilgisayarın buluttaki kimliği
  final String kimlik;
}

/// Kilit ekranındaki tahta QR kodunu çözer; başka bir kodsa null.
Tahta? parseTahtaUri(String raw) {
  final u = Uri.tryParse(raw.trim());
  if (u == null || u.scheme != 'labkilit' || u.host != 'tahta') return null;
  final q = u.queryParameters;
  final ad = (q['ad'] ?? '').trim();
  if (ad.isEmpty) return null;
  return Tahta(ad: ad, ip: q['ip'] ?? '', mac: q['mac'] ?? '', grup: (q['g'] ?? '').trim(), kimlik: q['c'] ?? '');
}

String sizeText(int n) {
  if (n >= 1024 * 1024) return '${(n / (1024 * 1024)).toStringAsFixed(1)} MB';
  if (n >= 1024) return '${(n / 1024).toStringAsFixed(0)} KB';
  return tr('{n} bayt', {'n': n});
}

// ---------------------------------------------------------------- Tahta ekranı

class TahtaPage extends StatefulWidget {
  const TahtaPage({super.key, required this.tahta, required this.keys});
  final Tahta tahta;
  final List<MobileKey> keys;

  @override
  State<TahtaPage> createState() => _TahtaPageState();
}

class _TahtaPageState extends State<TahtaPage> {
  Timer? _timer;

  @override
  void initState() {
    super.initState();
    _timer = Timer.periodic(const Duration(seconds: 1), (_) => setState(() {}));
    // QR okutmak tahtaya giriştir: öğretmen bugün bu sınıfı kilitleyip açabilir, dosya gönderebilir.
    final t = widget.tahta;
    Girisler.add(t.kimlik.isNotEmpty ? t.kimlik : 'ad:${t.ad}', t.grup);
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  Widget _codeCard(MobileKey k) {
    final scheme = Theme.of(context).colorScheme;
    final code = currentCode(k.secret);
    final left = secondsLeft();
    final urgent = left <= 5;
    return Card(
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(children: [
          Row(children: [
            const Icon(Icons.person_outline),
            const SizedBox(width: 8),
            Expanded(child: Text(k.name, style: Theme.of(context).textTheme.titleMedium)),
          ]),
          const SizedBox(height: 4),
          Text(
            code,
            style: TextStyle(
              fontSize: 52,
              fontWeight: FontWeight.bold,
              letterSpacing: 10,
              fontFeatures: const [FontFeature.tabularFigures()],
              color: urgent ? scheme.error : scheme.primary,
            ),
          ),
          const SizedBox(height: 8),
          LinearProgressIndicator(value: left / stepSecs, minHeight: 6, color: urgent ? scheme.error : scheme.primary),
          const SizedBox(height: 6),
          Text(tr('Tahtanın kilit ekranına bu kodu yazın ({sn} sn)', {'sn': left}), style: Theme.of(context).textTheme.bodySmall),
          if (k.cloud) ...[
            const SizedBox(height: 12),
            SizedBox(
              width: double.infinity,
              child: FilledButton.icon(
                onPressed: () => Navigator.push(
                  context,
                  MaterialPageRoute<void>(builder: (_) => DosyaGonderPage(anahtar: k, tahta: widget.tahta)),
                ),
                icon: const Icon(Icons.upload_file),
                label: Text(widget.tahta.grup.isEmpty
                    ? tr('Dosya gönder')
                    : tr('{sinif} sınıfına dosya gönder', {'sinif': widget.tahta.grup})),
              ),
            ),
            if (!k.yonetici && widget.tahta.grup.isEmpty)
              Padding(
                padding: const EdgeInsets.only(top: 6),
                child: Text(
                  tr('Bu tahtaya sınıf atanmamış. Öğretmen anahtarıyla dosya göndermek ve uzaktan kilitlemek için '
                      'yönetim panelinde tahtaya sınıf (grup) atanmalı.'),
                  style: Theme.of(context).textTheme.bodySmall,
                ),
              ),
          ],
        ]),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final cloud = widget.keys.any((k) => k.cloud);
    return Scaffold(
      appBar: AppBar(title: Text(tr('Kilit kodu'))),
      body: ListView(padding: const EdgeInsets.all(12), children: [
        if (widget.keys.isEmpty)
          Card(
            child: Padding(
              padding: const EdgeInsets.all(16),
              child: Text(tr('Kilit açma kodu için önce yönetim panelinden aldığınız anahtarı ekleyin.')),
            ),
          ),
        for (final k in widget.keys) _codeCard(k),
        if (widget.keys.isNotEmpty && !cloud)
          Padding(
            padding: const EdgeInsets.all(12),
            child: Text(
              tr('Dosya göndermek için anahtarın okula bağlı olması gerekir: yönetim panelinde mobil bulut açıkken '
                  'anahtarın QR kodunu yeniden okutun.'),
            ),
          ),
      ]),
    );
  }
}

// ---------------------------------------------------------------- Dosya gönderme

/// Sınıflara dosya gönderir. `tahta`: okutulan tahta (sınıfı seçili gelir). `okul` ile tahta okutmadan
/// da açılır; `hedefler` (sınıf ya da bilgisayar, bkz. hedef.dart) seçili gelir, boşsa (yalnızca yönetici) tümü.
/// Öğretmen anahtarı yalnızca okuttuğu tahtanın ya da giriş yaptığı sınıflardan birine veya oradaki
/// bilgisayarlara gönderir.
class DosyaGonderPage extends StatefulWidget {
  const DosyaGonderPage({super.key, this.anahtar, this.okul, this.tahta, this.hedefler = const []});
  final MobileKey? anahtar;
  final Okul? okul;
  final Tahta? tahta;
  final List<String> hedefler;

  @override
  State<DosyaGonderPage> createState() => _DosyaGonderPageState();
}

class _DosyaGonderPageState extends State<DosyaGonderPage> {
  Okul? _okul;
  String? _error;
  List<String> _groups = [];
  List<HedefPc> _pcs = [];
  Set<String> _selected = {};
  bool _all = false;
  XFile? _file;
  int _size = 0;
  double? _progress;

  @override
  void initState() {
    super.initState();
    _connect();
  }

  Future<void> _connect() async {
    try {
      var okul = widget.okul;
      if (okul == null) {
        final k = widget.anahtar!;
        okul = await Okul.connect(sid: k.okul, no: k.no, secret: k.secret, vt: k.vt);
      }
      final groups = <String>{};
      final pcs = await okul.computers();
      for (final p in pcs) {
        if (p.grup.trim().isNotEmpty) groups.add(p.grup.trim());
      }
      if (!okul.admin) {
        // Öğretmen: yalnızca okutulan tahtanın (güncel) sınıfı ya da giriş yapılan sınıflar.
        final t = widget.tahta;
        final izinli = <String>{};
        if (t != null) {
          final pc = pcs.where((p) => p.id == t.kimlik).firstOrNull;
          final g = (pc?.grup ?? t.grup).trim();
          if (g.isNotEmpty) izinli.add(g);
        } else {
          izinli.addAll(await teacherGroups(okul.teacher, pcs));
        }
        final acik = pcs.where((p) => izinli.contains(p.grup.trim())).map(HedefPc.canli).toList();
        final secili = t != null
            ? izinli.toSet()
            : widget.hedefler.where((h) => izinli.contains(h) || acik.any((p) => p.id == pcKimligi(h))).toSet();
        if (secili.isEmpty) {
          throw BulutHatasi(t != null
              ? tr('Bu tahtaya sınıf atanmamış. Öğretmen anahtarıyla dosya göndermek için yönetim panelinde tahtaya sınıf (grup) atanmalı.')
              : tr('Öğretmen anahtarıyla yalnızca bugün giriş yaptığınız (kodunuzu girdiğiniz ya da QR kodunu okuttuğunuz) tahtanın sınıfına dosya gönderebilirsiniz.'));
        }
        if (!mounted) return;
        setState(() {
          _okul = okul;
          _groups = izinli.toList()..sort((a, b) => a.toLowerCase().compareTo(b.toLowerCase()));
          _pcs = acik;
          _selected = secili;
        });
        return;
      }
      if (okul.admin) {
        try {
          final st = await okul.adminState();
          for (final g in (st?['gruplar'] as List? ?? [])) {
            if ('$g'.trim().isNotEmpty) groups.add('$g'.trim());
          }
        } catch (_) {}
      }
      final pre = widget.tahta == null ? widget.hedefler.toSet() : {widget.tahta!.grup.trim()}
        ..remove('');
      groups.addAll(pre.where((h) => pcKimligi(h) == null));
      if (!mounted) return;
      setState(() {
        _okul = okul;
        _groups = groups.toList()..sort((a, b) => a.toLowerCase().compareTo(b.toLowerCase()));
        _pcs = pcs.map(HedefPc.canli).toList();
        if (pre.isNotEmpty) {
          _selected = pre;
        } else if (okul!.admin && widget.tahta == null) {
          _all = true;
        }
      });
    } on AnahtarGecersiz catch (e) {
      if (mounted) leaveRevoked(context, e);
    } catch (e) {
      if (mounted) setState(() => _error = '$e');
    }
  }

  Future<void> _pick() async {
    final f = await openFile();
    if (f == null) return;
    final n = await f.length();
    if (n == 0) {
      if (mounted) toast(context, tr('Dosya boş.'));
      return;
    }
    if (n > maxUpload) {
      if (mounted) {
        toast(context, tr('Dosya en fazla {mb} MB olabilir (seçilen: {boyut}).', {'mb': maxUpload ~/ (1024 * 1024), 'boyut': sizeText(n)}));
      }
      return;
    }
    setState(() {
      _file = f;
      _size = n;
    });
  }

  Future<void> _send() async {
    final okul = _okul;
    final f = _file;
    if (okul == null || f == null) return;
    final gruplar = _all ? <String>[] : (_selected.toList()..sort());
    if (!_all && gruplar.isEmpty) {
      toast(context, tr('En az bir sınıf ya da bilgisayar seçin.'));
      return;
    }
    final target = _all ? tr('tüm sınıflar') : hedefMetni(gruplar);
    final ok = await run(context, () async {
      final data = await f.readAsBytes();
      if (data.length != _size || data.length > maxUpload) throw tr('Dosya okunamadı.');
      setState(() => _progress = 0);
      final upload = await okul.upload(data, (p) {
        if (mounted) setState(() => _progress = p);
      });
      await okul.change({
        'tur': 'dosya_gonder',
        'ad': f.name,
        'boyut': data.length,
        'gruplar': gruplar,
        'yukleme': upload,
        'parca': (data.length + partSize - 1) ~/ partSize,
        'ozet': sha256Hex(data),
        if (widget.tahta != null) 'tahta': widget.tahta!.ad,
      });
    }, done: tr('{dosya} gönderildi ({hedef}). Açık bilgisayarlar birkaç saniyede alır.', {'dosya': f.name, 'hedef': target}));
    if (!mounted) return;
    setState(() => _progress = null);
    if (ok) Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) {
    final okul = _okul;
    final busy = _progress != null;
    return Scaffold(
      appBar: AppBar(title: Text(tr('Dosya gönder'))),
      body: okul == null
          ? Center(
              child: _error == null
                  ? const CircularProgressIndicator()
                  : Padding(padding: const EdgeInsets.all(24), child: Text(_error!, textAlign: TextAlign.center)),
            )
          : ListView(padding: const EdgeInsets.all(12), children: [
              Card(
                child: ListTile(
                  leading: const Icon(Icons.attach_file),
                  title: Text(_file?.name ?? tr('Dosya seçin')),
                  subtitle: Text(_file == null
                      ? tr('En fazla {mb} MB; her tür dosya', {'mb': maxUpload ~/ (1024 * 1024)})
                      : sizeText(_size)),
                  trailing: OutlinedButton(onPressed: busy ? null : _pick, child: Text(_file == null ? tr('Seç') : tr('Değiştir'))),
                ),
              ),
              const SizedBox(height: 8),
              Padding(
                padding: const EdgeInsets.symmetric(horizontal: 4),
                child: Text(tr('Gönderilecek sınıflar ve bilgisayarlar'), style: const TextStyle(fontWeight: FontWeight.bold)),
              ),
              if (okul.admin)
                SwitchListTile(
                  title: Text(tr('Tüm sınıflar (tüm bilgisayarlar)')),
                  value: _all,
                  onChanged: busy ? null : (v) => setState(() => _all = v),
                ),
              if (!_all)
                Padding(
                  padding: const EdgeInsets.all(4),
                  child: _groups.isEmpty && _pcs.isEmpty
                      ? Text(tr('Henüz sınıf ya da bilgisayar yok.'))
                      : HedefSecici(
                          gruplar: _groups,
                          pcs: _pcs,
                          secili: _selected,
                          bosHepsi: false,
                          tekSinif: !okul.admin,
                          etkin: !busy,
                          onChanged: (s) => setState(() => _selected = s),
                        ),
                ),
              const SizedBox(height: 8),
              Padding(
                padding: const EdgeInsets.symmetric(horizontal: 4),
                child: Text(
                  tr('Dosya, seçilen sınıflardaki bilgisayarlarda KilitX/Drive/<sınıf> klasörüne iner. Yönetim paneli '
                      'açılınca sınıfın Google Drive klasörüne de konur; o sırada kapalı olan bilgisayarlar da alır. '
                      'Tek tek seçilen bilgisayarlara giden dosya Drive\'a konmaz; kapalıysa 7 gün içinde açılınca alır.'),
                  style: const TextStyle(fontSize: 12),
                ),
              ),
              const SizedBox(height: 16),
              if (busy) ...[
                LinearProgressIndicator(value: _progress),
                const SizedBox(height: 8),
                Text(tr('Yükleniyor… %{yuzde}', {'yuzde': ((_progress ?? 0) * 100).round()}), textAlign: TextAlign.center),
              ] else
                FilledButton.icon(
                  onPressed: _file == null ? null : _send,
                  icon: const Icon(Icons.send),
                  label: Text(tr('Gönder')),
                ),
            ]),
    );
  }
}

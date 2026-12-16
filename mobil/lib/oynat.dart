// Müzik / video oynatma: telefondan seçilen dosya (buluta şifreli parçalar hâlinde yüklenir) ya da yönetim
// panelinin oynatma listesindeki dosya, seçilen açık bilgisayarlarda oynatılır. Bilgisayar kilitliyse oynamaz.
//
// Komutlar common/src/oynat.rs ve common/src/bulut.rs (`Komut::Oynat`, `Komut::Oynatici`) ile aynıdır. Öğretmen
// anahtarı yalnızca giriş yaptığı tahtanın sınıfında, yönetici anahtarı tüm bilgisayarlarda oynatabilir.

import 'package:file_selector/file_selector.dart';
import 'package:flutter/material.dart';

import 'bulut.dart';
import 'bulut_sifre.dart';
import 'i18n.dart';
import 'tahta.dart' show sizeText;
import 'yonetim.dart' show run, toast;

const sesUzantilari = ['mp3', 'm4a', 'aac', 'wav', 'ogg', 'oga', 'opus', 'flac', 'wma'];
const videoUzantilari = ['mp4', 'm4v', 'webm', 'mkv', 'avi', 'mov', 'mpg', 'mpeg', 'wmv', 'ogv', 'flv'];

String _ext(String ad) => ad.contains('.') ? ad.split('.').last.toLowerCase() : '';

bool isAudio(String ad) => sesUzantilari.contains(_ext(ad));

bool isPlayable(String ad) => isAudio(ad) || videoUzantilari.contains(_ext(ad));

/// `oynat` komutu. `bulut` null ise dosya panelin oynatma listesinden (okul ağından) alınır;
/// `hedef` (bkz. hedef.dart): null tüm bilgisayarlar, sınıf adı ya da seçim listesi.
/// `bilgisayarlar` boş değilse hedeftekilerden yalnızca bunlar.
Map<String, dynamic> oynatKomutu({
  required Object? hedef,
  required List<String> bilgisayarlar,
  required Map<String, dynamic> oge,
  required bool tamEkran,
  required int ses,
  required bool tekrar,
  required bool kapatilabilir,
  Map<String, dynamic>? bulut,
}) =>
    {
      'tur': 'oynat',
      'grup': hedef,
      'bilgisayarlar': bilgisayarlar,
      'oge': oge,
      'ayar': {'tam_ekran': tamEkran, 'ses': ses, 'tekrar': tekrar, 'kapatilabilir': kapatilabilir},
      'bulut': bulut,
    };

/// `oynatici` komutu: duraklat, surdur, durdur, ses, tam_ekran, sar.
Map<String, dynamic> oynaticiKomutu(Object? hedef, List<String> bilgisayarlar, Map<String, dynamic> islem) =>
    {'tur': 'oynatici', 'grup': hedef, 'bilgisayarlar': bilgisayarlar, 'islem': islem};

class OynatPage extends StatefulWidget {
  const OynatPage({super.key, required this.okul, required this.hedef, required this.pcs, required this.baslik});
  final Okul okul;

  /// null: tüm bilgisayarlar (yalnızca yönetici)
  final Object? hedef;
  final List<Bilgisayar> pcs;
  final String baslik;

  @override
  State<OynatPage> createState() => _OynatPageState();
}

class _OynatPageState extends State<OynatPage> {
  late final List<Bilgisayar> _online = widget.pcs.where((p) => p.online).toList();

  /// Boş: hepsi
  final Set<String> _selected = {};

  /// Panelin oynatma listesi (yalnızca yöneticide)
  List<Map<String, dynamic>> _library = [];
  Map<String, dynamic>? _item;
  XFile? _file;
  int _size = 0;

  /// Yüklenmiş dosyanın kaydı: aynı dosya yeniden oynatılınca tekrar yüklenmez.
  Map<String, dynamic>? _uploaded;
  double? _progress;

  bool _full = true;
  bool _repeat = false;
  bool _closable = false;
  double _volume = 80;

  @override
  void initState() {
    super.initState();
    if (widget.okul.admin) _loadLibrary();
  }

  Future<void> _loadLibrary() async {
    try {
      final st = await widget.okul.adminState();
      final list = (st?['oynatma'] as List? ?? []).whereType<Map>().map((e) => Map<String, dynamic>.from(e)).toList();
      if (mounted) setState(() => _library = list);
    } catch (_) {
      // Liste okunamasa da telefondaki dosya oynatılabilir.
    }
  }

  List<String> get _targets => _selected.toList()..sort();

  Future<void> _pick() async {
    final f = await openFile();
    if (f == null) return;
    final n = await f.length();
    if (!mounted) return;
    if (!isPlayable(f.name)) {
      toast(context, tr('Yalnızca müzik ya da video dosyası oynatılabilir.'));
      return;
    }
    if (n == 0) {
      toast(context, tr('Dosya boş.'));
      return;
    }
    if (n > maxUpload) {
      toast(context, tr('Dosya en fazla {mb} MB olabilir (seçilen: {boyut}).', {'mb': maxUpload ~/ (1024 * 1024), 'boyut': sizeText(n)}));
      return;
    }
    setState(() {
      _file = f;
      _size = n;
      _uploaded = null;
      _item = null;
    });
  }

  Future<void> _play() async {
    final okul = widget.okul;
    final f = _file;
    final item = _item;
    if (item == null && f == null) return;
    await run(context, () async {
      if (item == null && _uploaded == null) {
        final data = await f!.readAsBytes();
        if (data.length != _size || data.length > maxUpload) throw tr('Dosya okunamadı.');
        if (mounted) setState(() => _progress = 0);
        final upload = await okul.upload(data, (p) {
          if (mounted) setState(() => _progress = p);
        });
        _uploaded = {
          'yukleme': upload,
          'parca': (data.length + partSize - 1) ~/ partSize,
          'ozet': sha256Hex(data),
        };
      }
      await okul.command(oynatKomutu(
        hedef: widget.hedef,
        bilgisayarlar: _targets,
        oge: item ?? {'no': 0, 'ad': f!.name, 'boyut': _size, 'etiket': ''},
        tamEkran: _full,
        ses: _volume.round(),
        tekrar: _repeat,
        kapatilabilir: _closable,
        bulut: item == null ? _uploaded : null,
      ));
    }, done: tr('Gönderildi. Kilidi açık bilgisayarlar dosyayı indirince oynatır.'));
    if (mounted) setState(() => _progress = null);
  }

  Future<void> _control(Map<String, dynamic> islem) =>
      run(context, () => widget.okul.command(oynaticiKomutu(widget.hedef, _targets, islem)), done: tr('Komut gönderildi.'));

  Widget _title(String text) => Padding(
        padding: const EdgeInsets.fromLTRB(4, 12, 4, 4),
        child: Text(text, style: const TextStyle(fontWeight: FontWeight.bold)),
      );

  Widget _button(IconData icon, String label, Map<String, dynamic> islem) =>
      OutlinedButton.icon(onPressed: () => _control(islem), icon: Icon(icon), label: Text(label));

  @override
  Widget build(BuildContext context) {
    final busy = _progress != null;
    final locked = _online.where((p) => p.kilitli && (_selected.isEmpty || _selected.contains(p.id))).length;
    return Scaffold(
      appBar: AppBar(title: Text(tr('Oynat — {hedef}', {'hedef': widget.baslik}))),
      body: ListView(padding: const EdgeInsets.all(12), children: [
        Card(
          child: ListTile(
            leading: Icon(_file != null && isAudio(_file!.name) ? Icons.music_note : Icons.movie_outlined),
            title: Text(_file?.name ?? tr('Telefondan müzik ya da video seçin')),
            subtitle: Text(_file == null ? tr('En fazla {mb} MB', {'mb': maxUpload ~/ (1024 * 1024)}) : sizeText(_size)),
            selected: _file != null && _item == null,
            onTap: _file == null || busy ? null : () => setState(() => _item = null),
            trailing: OutlinedButton(onPressed: busy ? null : _pick, child: Text(_file == null ? tr('Seç') : tr('Değiştir'))),
          ),
        ),
        if (_library.isNotEmpty) ...[
          _title(tr('Yönetim panelindeki liste')),
          for (final o in _library)
            ListTile(
              dense: true,
              leading: Icon(isAudio('${o['ad']}') ? Icons.music_note : Icons.movie_outlined),
              title: Text('${o['ad']}'),
              subtitle: Text(sizeText((o['boyut'] as num?)?.toInt() ?? 0)),
              trailing: _item?['no'] == o['no'] ? const Icon(Icons.check) : null,
              selected: _item?['no'] == o['no'],
              onTap: busy ? null : () => setState(() => _item = o),
            ),
          Text(tr('Bu dosyalar okul ağından iner; yönetim paneli açık olmalı.'), style: const TextStyle(fontSize: 12)),
        ],
        _title(tr('Bilgisayarlar')),
        if (_online.isEmpty)
          Text(tr('Açık bilgisayar yok.'))
        else
          Wrap(spacing: 8, runSpacing: 4, children: [
            FilterChip(
              label: Text(tr('Hepsi')),
              selected: _selected.isEmpty,
              onSelected: busy ? null : (_) => setState(_selected.clear),
            ),
            for (final p in _online)
              FilterChip(
                avatar: Icon(p.kilitli ? Icons.lock : Icons.lock_open, size: 16),
                label: Text(p.ad),
                selected: _selected.contains(p.id),
                onSelected: busy ? null : (v) => setState(() => v ? _selected.add(p.id) : _selected.remove(p.id)),
              ),
          ]),
        if (locked > 0)
          Padding(
            padding: const EdgeInsets.all(4),
            child: Text(
              tr('{n} bilgisayar kilitli; yalnızca kilidi açık bilgisayarlarda oynatılır.', {'n': locked}),
              style: const TextStyle(fontSize: 12, color: Colors.deepOrange),
            ),
          ),
        _title(tr('Ayarlar')),
        SwitchListTile(
          title: Text(tr('Video tam ekran')),
          value: _full,
          onChanged: (v) {
            setState(() => _full = v);
          },
        ),
        SwitchListTile(title: Text(tr('Bitince baştan başlasın')), value: _repeat, onChanged: (v) => setState(() => _repeat = v)),
        SwitchListTile(title: Text(tr('Öğrenci kapatabilsin')), value: _closable, onChanged: (v) => setState(() => _closable = v)),
        ListTile(
          leading: const Icon(Icons.volume_up_outlined),
          title: Slider(
            value: _volume,
            max: 100,
            divisions: 20,
            label: '%${_volume.round()}',
            onChanged: (v) => setState(() => _volume = v),
          ),
          trailing: Text('%${_volume.round()}'),
        ),
        const SizedBox(height: 8),
        if (busy) ...[
          LinearProgressIndicator(value: _progress),
          const SizedBox(height: 8),
          Text(tr('Yükleniyor… %{yuzde}', {'yuzde': ((_progress ?? 0) * 100).round()}), textAlign: TextAlign.center),
        ] else
          FilledButton.icon(
            onPressed: (_file == null && _item == null) || _online.isEmpty ? null : _play,
            icon: const Icon(Icons.play_arrow),
            label: Text(tr('Oynat')),
          ),
        _title(tr('Oynatılanı yönet')),
        Wrap(spacing: 8, runSpacing: 8, children: [
          _button(Icons.pause, tr('Duraklat'), {'ad': 'duraklat'}),
          _button(Icons.play_arrow, tr('Sürdür'), {'ad': 'surdur'}),
          _button(Icons.stop, tr('Durdur'), {'ad': 'durdur'}),
          _button(Icons.skip_previous, tr('Başa dön'), {'ad': 'sar', 'saniye': -1000000}),
          _button(Icons.replay_10, tr('10 sn geri'), {'ad': 'sar', 'saniye': -10}),
          _button(Icons.forward_10, tr('10 sn ileri'), {'ad': 'sar', 'saniye': 10}),
          _button(Icons.volume_up_outlined, tr('Sesi uygula'), {'ad': 'ses', 'duzey': _volume.round()}),
          _button(Icons.fullscreen, tr('Ekranı uygula'), {'ad': 'tam_ekran', 'acik': _full}),
        ]),
      ]),
    );
  }
}

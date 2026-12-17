// KilitX Mobil
//
// Öğretmene yönetim panelinde verilen mobil anahtar (ör. ABCD-EFGH-JKLM-NPQR) bir kez
// girilir ya da paneldeki QR kodu okutulur; uygulama her 30 saniyede değişen 5 haneli kilit açma kodunu gösterir.
// Kod, öğrenci bilgisayarındaki kilit ekranına yazılır. Kod üretmek için internet gerekmez
// (kamera yalnızca QR okutmada açılır); telefonun saati doğru olmalıdır.
//
// Panelde mobil köprü açıksa QR kod okul bilgisini de taşır: öğretmen internet üzerinden istediği
// sınıfı kilitler / açar; yönetici anahtarı duyuru, bildirim, kilit ekranı medyası, ayarlar ve
// anahtarları da yönetir (bkz. bulut.dart, yonetim.dart). Yönetim panelinin açık olması gerekmez.
//
// Kilit ekranındaki tahta QR kodu okutulunca tahtanın adı, IP / MAC adresi ve sınıfı gösterilir,
// kilidi açacak kod üretilir ve o sınıfa dosya gönderilebilir (bkz. tahta.dart).
//
// Web sürümü (Firebase Hosting) aynı koddan `flutter build web` ile derlenir. Anahtarlar yalnızca
// telefonun tarayıcısında (localStorage) saklanır, sunucuya gönderilmez; sayfa bir kez açıldıktan
// sonra çevrimdışı da çalışır (web/sw.js).

import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:image_picker/image_picker.dart';
import 'package:mobile_scanner/mobile_scanner.dart';
import 'package:shared_preferences/shared_preferences.dart';

import 'ayarlar.dart';
import 'bulut.dart';
import 'i18n.dart';
import 'qr_resim.dart';
import 'sifreli_metin.dart';
import 'tahta.dart';
import 'totp.dart';
import 'yonetim.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  await I18n.init();
  runApp(const KilitXApp());
}

/// Sürüm, derlemede `--dart-define=APP_VERSION=x.y.z` ile verilir.
const String appVersion = String.fromEnvironment('APP_VERSION', defaultValue: '1.24.0');

void showAboutPage(BuildContext context) {
  Navigator.push(context, MaterialPageRoute<void>(builder: (_) => const AboutPage()));
}

class AboutPage extends StatelessWidget {
  const AboutPage({super.key});

  @override
  Widget build(BuildContext context) {
    final t = Theme.of(context).textTheme;
    return Scaffold(
      appBar: AppBar(title: Text(tr('Hakkında'))),
      body: ListView(
        padding: const EdgeInsets.all(24),
        children: [
          Center(child: Image.asset('assets/ikon/kilitx-256.png', width: 112, height: 112)),
          const SizedBox(height: 12),
          Text('KilitX Mobil', style: t.headlineSmall, textAlign: TextAlign.center),
          Text(tr('Sürüm {surum}', {'surum': appVersion}), style: t.bodyMedium, textAlign: TextAlign.center),
          const SizedBox(height: 24),
          Text(
            tr('Öğretmene yönetim panelinde verilen mobil anahtarla her 30 saniyede değişen '
                '5 haneli kilit açma kodunu üretir. Kod telefonda üretilir, internet bağlantısı gerekmez; '
                'telefonun saatinin doğru olması yeterlidir.'),
            textAlign: TextAlign.center,
          ),
          if (kIsWeb) ...[
            const SizedBox(height: 16),
            Text(
              tr('Web sürümü: anahtarlar yalnızca bu tarayıcıda saklanır, hiçbir sunucuya gönderilmez. '
                  'Tarayıcı verilerini silerseniz anahtarları yeniden eklemeniz gerekir. '
                  'Sayfayı "Ana ekrana ekle" ile uygulama gibi kullanabilirsiniz; bir kez açıldıktan sonra çevrimdışı da çalışır.'),
              textAlign: TextAlign.center,
            ),
          ],
          const SizedBox(height: 24),
          const LanguagePicker(),
          const SizedBox(height: 32),
          Text(tr('Volkan Sarı tarafından yapay zekâ desteğiyle geliştirildi.'), textAlign: TextAlign.center),
          const SizedBox(height: 4),
          Text(tr('MIT lisansıyla dağıtılır.'), textAlign: TextAlign.center),
        ],
      ),
    );
  }
}

/// Dil seçimi penceresi (ana ekrandaki dil düğmesi). Seçim hemen uygulanır ve saklanır.
Future<void> showLanguageDialog(BuildContext context) async {
  final choice = await showDialog<String>(
    context: context,
    builder: (c) => SimpleDialog(
      title: Text(tr('Dil')),
      children: [
        for (final e in {'': tr('Otomatik (cihazın dili)'), ...I18n.languages}.entries)
          SimpleDialogOption(
            onPressed: () => Navigator.pop(c, e.key),
            child: Row(children: [
              Icon(e.key == I18n.choice ? Icons.radio_button_checked : Icons.radio_button_unchecked, size: 20),
              const SizedBox(width: 12),
              Text(e.value),
            ]),
          ),
      ],
    ),
  );
  if (choice != null) await I18n.setChoice(choice);
}

/// Arayüz dili seçimi (Hakkında sayfasında).
class LanguagePicker extends StatefulWidget {
  const LanguagePicker({super.key});

  @override
  State<LanguagePicker> createState() => _LanguagePickerState();
}

class _LanguagePickerState extends State<LanguagePicker> {
  @override
  Widget build(BuildContext context) {
    return Row(
      mainAxisAlignment: MainAxisAlignment.center,
      children: [
        Text(tr('Dil')),
        const SizedBox(width: 12),
        DropdownButton<String>(
          value: I18n.choice,
          items: [
            DropdownMenuItem(value: '', child: Text(tr('Otomatik (cihazın dili)'))),
            for (final e in I18n.languages.entries) DropdownMenuItem(value: e.key, child: Text(e.value)),
          ],
          onChanged: (v) async {
            await I18n.setChoice(v ?? '');
            if (mounted) setState(() {});
          },
        ),
      ],
    );
  }
}

class KilitXApp extends StatelessWidget {
  const KilitXApp({super.key});

  @override
  Widget build(BuildContext context) {
    // Dil değişince tüm arayüz yeniden çizilir.
    return ValueListenableBuilder<String>(
      valueListenable: I18n.language,
      builder: (context, lang, _) => MaterialApp(
        key: ValueKey(lang),
        title: 'KilitX Mobil',
        debugShowCheckedModeBanner: false,
        theme: ThemeData(colorSchemeSeed: const Color(0xFF123460), useMaterial3: true),
        darkTheme: ThemeData(colorSchemeSeed: const Color(0xFF123460), brightness: Brightness.dark, useMaterial3: true),
        home: const HomePage(),
      ),
    );
  }
}

/// Telefonda kayıtlı bir mobil anahtar. `okul` doluysa mobil buluta bağlıdır.
class MobileKey {
  MobileKey(this.name, this.secret, {this.okul = '', this.no = 0, this.yonetici = false, this.vt = ''});
  final String name;
  final String secret;
  final String okul;

  /// Okulun kendi Firebase veritabanı (sunucu adı); eski QR kodlarda boş
  final String vt;
  final int no;
  final bool yonetici;

  bool get cloud => okul.isNotEmpty && no > 0 && vt.isNotEmpty;

  /// Eski ortak veritabanına bağlıydı: okulun kendi veritabanına bağlanması gerekir.
  bool get needsLink => okul.isNotEmpty && vt.isEmpty;

  static MobileKey fromLink(KeyLink k, String name) => MobileKey(name, k.secret, okul: k.okul, no: k.no, yonetici: k.yonetici, vt: k.vt);

  Map<String, Object> toJson() => {'ad': name, 'anahtar': secret, if (okul.isNotEmpty) ...{'okul': okul, 'no': no, 'yonetici': yonetici, if (vt.isNotEmpty) 'vt': vt}};
  static MobileKey fromJson(Map<String, dynamic> j) => MobileKey(
        j['ad'] as String? ?? '',
        j['anahtar'] as String? ?? '',
        okul: j['okul'] as String? ?? '',
        no: (j['no'] as num?)?.toInt() ?? 0,
        yonetici: j['yonetici'] == true,
        vt: j['vt'] as String? ?? '',
      );
}

class KeyStore {
  static const _prefsKey = 'anahtarlar';

  static Future<List<MobileKey>> load() async {
    final p = await SharedPreferences.getInstance();
    final raw = p.getString(_prefsKey);
    if (raw == null) return [];
    try {
      return (jsonDecode(raw) as List).map((e) => MobileKey.fromJson(e as Map<String, dynamic>)).toList();
    } catch (_) {
      return [];
    }
  }

  static Future<void> save(List<MobileKey> keys) async {
    final p = await SharedPreferences.getInstance();
    await p.setString(_prefsKey, jsonEncode(keys.map((k) => k.toJson()).toList()));
  }

  /// Bağlantı QR kodundan alınan bulut ayarları; sonradan elle eklenen anahtarlar da bununla bağlanır.
  static Future<Baglanti?> loadBaglanti() async {
    final p = await SharedPreferences.getInstance();
    return gecerliBaglanti(p.getString('baglanti_okul') ?? '', p.getString('baglanti_vt') ?? '');
  }

  static Future<void> saveBaglanti(Baglanti b) async {
    final p = await SharedPreferences.getInstance();
    await p.setString('baglanti_okul', b.okul);
    await p.setString('baglanti_vt', b.vt);
  }
}

class HomePage extends StatefulWidget {
  const HomePage({super.key});

  @override
  State<HomePage> createState() => _HomePageState();
}

class _HomePageState extends State<HomePage> {
  List<MobileKey> _keys = [];
  bool _loading = true;
  Timer? _timer;

  @override
  void initState() {
    super.initState();
    KeyStore.load().then((k) => setState(() {
          _keys = k;
          _loading = false;
        }));
    // Kod ve geri sayım her saniye yenilenir.
    _timer = Timer.periodic(const Duration(seconds: 1), (_) => setState(() {}));
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  /// Okulun kayıtlarında bulunan anahtarları bu okula bağlar; bağlanan anahtar sayısını döner.
  Future<int> _attach(Baglanti b) async {
    final found = await findKeys(b, _keys.map((k) => k.secret).toList());
    if (found.isEmpty || !mounted) return 0;
    setState(() => _keys = [
          for (final k in _keys)
            if (found[k.secret] case final f?) MobileKey(k.name, k.secret, okul: b.okul, no: f.no, yonetici: f.yonetici, vt: b.vt) else k,
        ]);
    await KeyStore.save(_keys);
    return found.length;
  }

  Future<void> _openSettings() async {
    await Navigator.push(
      context,
      MaterialPageRoute<void>(builder: (_) => AyarlarPage(keyCount: _keys.length, onConnect: _attach)),
    );
  }

  /// Okul bilgili anahtarın bağlantısı saklanır; sonradan elle eklenen anahtarlar da bununla bağlanır.
  Future<void> _remember(MobileKey k) async {
    final b = gecerliBaglanti(k.okul, k.vt);
    if (b != null) await KeyStore.saveBaglanti(b);
  }

  Future<void> _addKey() async {
    final k = await showDialog<MobileKey>(context: context, builder: (_) => const AddKeyDialog());
    if (k == null || !mounted) return;
    final same = normalizeSecret(k.secret);
    final i = _keys.indexWhere((e) => normalizeSecret(e.secret) == same);
    final changed = i >= 0 && (k.okul, k.no, k.yonetici, k.vt) != (_keys[i].okul, _keys[i].no, _keys[i].yonetici, _keys[i].vt);
    if (changed && k.cloud) {
      // Aynı anahtarın okul bilgili (yeni) QR kodu okutuldu: internet özellikleri açılır ya da okulun yeni
      // kimliği / veritabanı alınır.
      setState(() => _keys[i] = MobileKey(_keys[i].name, _keys[i].secret, okul: k.okul, no: k.no, yonetici: k.yonetici, vt: k.vt));
      await KeyStore.save(_keys);
      await _remember(k);
      if (!mounted) return;
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text(tr('"{ad}" anahtarı okula bağlandı', {'ad': _keys[i].name}))),
      );
      return;
    }
    if (i >= 0) {
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text(tr('Bu anahtar zaten kayıtlı: "{ad}"', {'ad': _keys[i].name}))),
      );
      return;
    }
    setState(() => _keys.add(k));
    await KeyStore.save(_keys);
    if (!mounted) return;
    ScaffoldMessenger.of(context).showSnackBar(
      SnackBar(content: Text(tr('"{ad}" anahtarı kaydedildi', {'ad': k.name})), duration: const Duration(seconds: 2)),
    );
    if (k.cloud) return _remember(k);
    // Elle girilen anahtar okul bilgisi taşımaz; daha önce okutulan bağlantıyla okula bağlanır.
    final b = await KeyStore.loadBaglanti();
    if (b == null) return;
    try {
      await _attach(b);
    } catch (_) {
      // İnternet yoksa anahtar yine kod üretir; bağlantı Ayarlar'dan yinelenebilir.
    }
  }

  /// Kilit ekranındaki tahta QR kodunu okutur: tahta bilgisi, kod ve dosya gönderme.
  Future<void> _scanBoard() async {
    final t = await Navigator.push<Tahta>(
      context,
      MaterialPageRoute(
        builder: (_) => ScanPage<Tahta>(
          parse: parseTahtaUri,
          title: tr('Tahtayı okut'),
          help: tr('Tahtanın kilit ekranında "Kilidi Aç" düğmesine basın; açılan paneldeki QR kodu çerçeveye alın.'),
          wrong: tr('Bu bir KilitX tahta kodu değil. Kilit ekranında "Kilidi Aç" panelindeki QR kodu okutun.'),
        ),
      ),
    );
    if (t == null || !mounted) return;
    await Navigator.push(context, MaterialPageRoute<void>(builder: (_) => TahtaPage(tahta: t, keys: _keys)));
  }

  Future<void> _deleteKey(int i) async {
    final ok = await showDialog<bool>(
      context: context,
      builder: (c) => AlertDialog(
        title: Text(tr('Anahtarı sil')),
        content: Text(tr('"{ad}" anahtarı bu telefondan silinsin mi?', {'ad': _keys[i].name})),
        actions: [
          TextButton(onPressed: () => Navigator.pop(c, false), child: Text(tr('Vazgeç'))),
          FilledButton(onPressed: () => Navigator.pop(c, true), child: Text(tr('Sil'))),
        ],
      ),
    );
    if (ok != true) return;
    setState(() => _keys.removeAt(i));
    await KeyStore.save(_keys);
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(
        title: const Text('KilitX Mobil'),
        actions: [
          IconButton(
            tooltip: tr('Tahtayı okut (kod ve dosya gönderme)'),
            icon: const Icon(Icons.qr_code_scanner),
            onPressed: _scanBoard,
          ),
          IconButton(
            tooltip: tr('Ayarlar'),
            icon: const Icon(Icons.settings_outlined),
            onPressed: _openSettings,
          ),
          IconButton(
            tooltip: tr('Hakkında'),
            icon: const Icon(Icons.info_outline),
            onPressed: () => showAboutPage(context),
          ),
        ],
      ),
      floatingActionButton: FloatingActionButton.extended(
        onPressed: _addKey,
        icon: const Icon(Icons.add),
        label: Text(tr('Anahtar ekle')),
      ),
      body: _loading
          ? const Center(child: CircularProgressIndicator())
          : _keys.isEmpty
              ? const _EmptyState()
              : ListView.builder(
                  padding: const EdgeInsets.fromLTRB(16, 16, 16, 96),
                  itemCount: _keys.length,
                  itemBuilder: (c, i) => CodeCard(
                    item: _keys[i],
                    onDelete: () => _deleteKey(i),
                    onCloud: () => Navigator.push(context, MaterialPageRoute<void>(builder: (_) => OkulPage(anahtar: _keys[i]))),
                  ),
                ),
    );
  }
}

class _EmptyState extends StatelessWidget {
  const _EmptyState();

  @override
  Widget build(BuildContext context) {
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(32),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            const Icon(Icons.lock_clock, size: 72),
            const SizedBox(height: 16),
            Text(tr('Henüz anahtar yok'), style: const TextStyle(fontSize: 20, fontWeight: FontWeight.bold)),
            const SizedBox(height: 8),
            Text(
              tr('"Anahtar ekle" ile yönetim panelindeki QR kodu okutun ya da size verilen '
                  'anahtarı (ör. ABCD-EFGH-JKLM-NPQR) elle girin.'),
              textAlign: TextAlign.center,
            ),
          ],
        ),
      ),
    );
  }
}

/// Bir anahtarın güncel kodunu ve geri sayımı gösteren kart.
class CodeCard extends StatelessWidget {
  const CodeCard({super.key, required this.item, required this.onDelete, required this.onCloud});
  final MobileKey item;
  final VoidCallback onDelete;
  final VoidCallback onCloud;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final code = currentCode(item.secret);
    final left = secondsLeft();
    final next = codeAt(item.secret, stepOf(unixNow()) + 1);
    final urgent = left <= 5;
    return Card(
      margin: const EdgeInsets.only(bottom: 16),
      child: InkWell(
        borderRadius: BorderRadius.circular(12),
        onTap: () {
          Clipboard.setData(ClipboardData(text: code));
          ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(tr('Kod kopyalandı')), duration: const Duration(seconds: 1)));
        },
        onLongPress: onDelete,
        child: Padding(
          padding: const EdgeInsets.all(20),
          child: Column(
            children: [
              Row(
                children: [
                  const Icon(Icons.person_outline),
                  const SizedBox(width: 8),
                  Expanded(child: Text(item.name, style: Theme.of(context).textTheme.titleMedium)),
                  IconButton(onPressed: onDelete, icon: const Icon(Icons.delete_outline), tooltip: tr('Sil')),
                ],
              ),
              const SizedBox(height: 8),
              Text(
                code,
                style: TextStyle(
                  fontSize: 64,
                  fontWeight: FontWeight.bold,
                  letterSpacing: 12,
                  fontFeatures: const [FontFeature.tabularFigures()],
                  color: urgent ? scheme.error : scheme.primary,
                ),
              ),
              const SizedBox(height: 12),
              ClipRRect(
                borderRadius: BorderRadius.circular(4),
                child: LinearProgressIndicator(
                  value: left / stepSecs,
                  minHeight: 8,
                  color: urgent ? scheme.error : scheme.primary,
                ),
              ),
              const SizedBox(height: 8),
              Text(
                urgent
                    ? tr('{sn} sn kaldı — sonraki kod: {kod}', {'sn': left, 'kod': next})
                    : tr('Kod {sn} saniye sonra değişecek', {'sn': left}),
                style: Theme.of(context).textTheme.bodySmall,
              ),
              if (item.needsLink) ...[
                const SizedBox(height: 12),
                Text(
                  tr('Ortak veritabanı kaldırıldı. İnternetten yönetim için Ayarlar\'dan okulunuzun bağlantı QR kodunu okutun.'),
                  style: Theme.of(context).textTheme.bodySmall?.copyWith(color: scheme.error),
                  textAlign: TextAlign.center,
                ),
              ],
              if (item.cloud) ...[
                const SizedBox(height: 12),
                SizedBox(
                  width: double.infinity,
                  child: FilledButton.tonalIcon(
                    onPressed: onCloud,
                    icon: Icon(item.yonetici ? Icons.admin_panel_settings_outlined : Icons.meeting_room_outlined),
                    label: Text(item.yonetici ? tr('Sınıflar ve yönetim') : tr('Sınıflarım (kilitle / aç)')),
                  ),
                ),
              ],
            ],
          ),
        ),
      ),
    );
  }
}

class AddKeyDialog extends StatefulWidget {
  const AddKeyDialog({super.key});

  @override
  State<AddKeyDialog> createState() => _AddKeyDialogState();
}

class _AddKeyDialogState extends State<AddKeyDialog> {
  final _name = TextEditingController();
  final _secret = TextEditingController();
  String? _error;

  /// QR kod resmi çözülüyor
  bool _reading = false;

  @override
  void dispose() {
    _name.dispose();
    _secret.dispose();
    super.dispose();
  }

  void _save() {
    final secret = upperInput(_secret.text);
    final problem = secretProblem(secret);
    if (problem != null) {
      setState(() => _error = problem);
      return;
    }
    // Ad isteğe bağlıdır; boş bırakılırsa varsayılan ad kullanılır.
    final name = _name.text.trim().isEmpty ? 'KilitX' : _name.text.trim();
    Navigator.pop(context, MobileKey(name, formatSecret(secret)));
  }

  /// QR kodu okutur; geçerli bir anahtar okunursa sorulmadan kaydedilir.
  Future<void> _scan() async {
    final k = await Navigator.push<KeyLink>(
      context,
      MaterialPageRoute(
        builder: (_) => ScanPage<KeyLink>(
          parse: parseKeyUri,
          help: tr('Yönetim panelinde Anahtarlar → Kayıtlı Anahtarlar → "QR kodu göster" ile açılan kodu '
              'çerçeveye alın. Anahtar okununca kendiliğinden kaydedilir.'),
          wrong: tr('Bu bir KilitX anahtarı değil. Yönetim panelindeki QR kodu okutun.'),
        ),
      ),
    );
    if (k == null || !mounted) return;
    // Ad önce QR koddan (öğretmen adı), yoksa elle yazılandan alınır.
    final typed = _name.text.trim();
    final name = k.name.isNotEmpty ? k.name : (typed.isNotEmpty ? typed : 'KilitX');
    Navigator.pop(context, MobileKey.fromLink(k, name));
  }

  Future<void> _fromText() async {
    final k = await showDialog<KeyLink>(
      context: context,
      builder: (_) => SifreliMetinDialog<KeyLink>(
        parse: parseKeyUri,
        wrong: tr('Bu metin anahtar değil, okul bağlantısı içeriyor. Ayarlar\'dan ekleyin.'),
      ),
    );
    if (k == null || !mounted) return;
    final typed = _name.text.trim();
    Navigator.pop(context, MobileKey.fromLink(k, k.name.isNotEmpty ? k.name : (typed.isNotEmpty ? typed : 'KilitX')));
  }

  /// QR kod resmini (ör. panelden indirilen, altında öğretmen adı yazan resim) seçip okur.
  Future<void> _fromImage() async {
    final XFile? img;
    try {
      img = await ImagePicker().pickImage(source: ImageSource.gallery, requestFullMetadata: false);
    } catch (e) {
      setState(() => _error = tr('Resim seçilemedi: {hata}', {'hata': e}));
      return;
    }
    if (img == null || !mounted) return;
    setState(() {
      _reading = true;
      _error = null;
    });
    List<String> texts;
    try {
      texts = await decodeQrImage(img.path);
    } catch (e) {
      if (mounted) {
        setState(() {
          _reading = false;
          _error = '$e';
        });
      }
      return;
    }
    if (!mounted) return;
    setState(() => _reading = false);
    for (final t in texts) {
      final k = parseKeyUri(t);
      if (k == null) continue;
      final typed = _name.text.trim();
      final name = k.name.isNotEmpty ? k.name : (typed.isNotEmpty ? typed : 'KilitX');
      Navigator.pop(context, MobileKey.fromLink(k, name));
      return;
    }
    setState(() => _error = texts.isEmpty
        ? tr('Resimde QR kod bulunamadı. Yönetim panelinden alınan QR kod resmini seçin; resim net ve kırpılmamış olmalı.')
        : tr('Resimdeki QR kod bir KilitX anahtarı değil.'));
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: Text(tr('Anahtar ekle')),
      content: SingleChildScrollView(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            SizedBox(
              width: double.infinity,
              child: FilledButton.tonalIcon(
                onPressed: _scan,
                icon: const Icon(Icons.qr_code_scanner),
                label: Text(tr('QR kodu okut')),
              ),
            ),
            const SizedBox(height: 8),
            SizedBox(
              width: double.infinity,
              child: OutlinedButton.icon(
                onPressed: _reading ? null : _fromImage,
                icon: _reading
                    ? const SizedBox(width: 18, height: 18, child: CircularProgressIndicator(strokeWidth: 2))
                    : const Icon(Icons.image_outlined),
                label: Text(_reading ? tr('Resim okunuyor…') : tr('QR kod resmi yükle')),
              ),
            ),
            const SizedBox(height: 8),
            SizedBox(
              width: double.infinity,
              child: OutlinedButton.icon(
                onPressed: _reading ? null : _fromText,
                icon: const Icon(Icons.enhanced_encryption_outlined),
                label: Text(tr('Şifreli metinle ekle')),
              ),
            ),
            const SizedBox(height: 4),
            Text(
              tr('Yönetim paneli: Anahtarlar → Kayıtlı Anahtarlar → QR kodu göster. '
                  'Panelden indirilen ya da size gönderilen QR kod resmini de yükleyebilirsiniz.'),
              style: Theme.of(context).textTheme.bodySmall,
              textAlign: TextAlign.center,
            ),
            const SizedBox(height: 8),
            Row(children: [
              const Expanded(child: Divider()),
              Padding(padding: const EdgeInsets.symmetric(horizontal: 8), child: Text(tr('veya elle girin'))),
              const Expanded(child: Divider()),
            ]),
            TextField(
              controller: _name,
              decoration: InputDecoration(labelText: tr('Ad (isteğe bağlı)'), hintText: tr('ör. Bilişim Lab 1')),
              textCapitalization: TextCapitalization.words,
            ),
            const SizedBox(height: 12),
            TextField(
              controller: _secret,
              decoration: InputDecoration(
                labelText: tr('Mobil anahtar'),
                hintText: 'ABCD-EFGH-JKLM-NPQR',
                helperText: tr('{n}/16 karakter (tireler sayılmaz)', {'n': upperInput(_secret.text).length}),
              ),
              textCapitalization: TextCapitalization.characters,
              keyboardType: TextInputType.visiblePassword,
              autocorrect: false,
              enableSuggestions: false,
              style: const TextStyle(fontFamily: 'monospace', letterSpacing: 2),
              onChanged: (_) => setState(() => _error = null),
              onSubmitted: (_) => _save(),
            ),
            if (_error != null) ...[
              const SizedBox(height: 12),
              Text(_error!, style: TextStyle(color: Theme.of(context).colorScheme.error)),
            ],
          ],
        ),
      ),
      actions: [
        TextButton(onPressed: () => Navigator.pop(context), child: Text(tr('Vazgeç'))),
        FilledButton(onPressed: _save, child: Text(tr('Kaydet'))),
      ],
    );
  }
}

/// Yönetim panelindeki QR kodu kamerayla okur; geçerli bir KilitX anahtarı bulunca
/// `({name, secret})` ile kapanır.
/// QR kod okutma sayfası; `parse` geçerli bir değer döndürünce sayfa onu döndürerek kapanır.
class ScanPage<T> extends StatefulWidget {
  const ScanPage({super.key, required this.parse, required this.help, required this.wrong, this.title});
  final T? Function(String) parse;

  /// Başlık; verilmezse "QR kodu okut".
  final String? title;
  final String help;
  final String wrong;

  @override
  State<ScanPage<T>> createState() => _ScanPageState<T>();
}

class _ScanPageState<T> extends State<ScanPage<T>> {
  final _controller = MobileScannerController(
    formats: const [BarcodeFormat.qrCode],
    detectionSpeed: DetectionSpeed.noDuplicates,
  );
  bool _done = false;
  String? _hint;

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  void _onDetect(BarcodeCapture capture) {
    if (_done) return;
    for (final b in capture.barcodes) {
      final k = widget.parse(b.rawValue ?? '');
      if (k != null) {
        _done = true;
        Navigator.pop(context, k);
        return;
      }
    }
    setState(() => _hint = widget.wrong);
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: Text(widget.title ?? tr('QR kodu okut'))),
      body: Stack(
        children: [
          MobileScanner(
            controller: _controller,
            onDetect: _onDetect,
            errorBuilder: (context, error) => Center(
              child: Padding(
                padding: const EdgeInsets.all(32),
                child: Text(
                  error.errorCode == MobileScannerErrorCode.permissionDenied
                      ? (kIsWeb
                          ? tr('Kamera izni verilmedi. Tarayıcının site ayarlarından bu sayfa için kamera iznini açın '
                              'ya da anahtarı elle girin.')
                          : tr('Kamera izni verilmedi. Telefonun ayarlarından KilitX Mobil için kamera iznini açın '
                              'ya da anahtarı elle girin.'))
                      : tr('Kamera açılamadı. Anahtarı elle girebilirsiniz.'),
                  textAlign: TextAlign.center,
                  style: const TextStyle(color: Colors.white),
                ),
              ),
            ),
          ),
          Align(
            alignment: Alignment.bottomCenter,
            child: Container(
              width: double.infinity,
              color: Colors.black54,
              padding: const EdgeInsets.all(16),
              child: Text(
                _hint ?? widget.help,
                textAlign: TextAlign.center,
                style: const TextStyle(color: Colors.white),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

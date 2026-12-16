// Ayarlar: okulun bulut ayarlarını panelin bağlantı QR koduyla alma, dil ve uygulama bilgisi.
//
// Bağlantı QR kodu (Ayarlar → 📱 Mobil → "Bağlantı QR kodunu göster") yalnızca okul kimliğini ve okulun Firebase
// veritabanını taşır. Telefondaki anahtarlar okulun kayıtlarında bulunup bağlanır; her anahtarın QR kodunu yeniden
// okutmak gerekmez.

import 'package:flutter/material.dart';
import 'package:image_picker/image_picker.dart';

import 'i18n.dart';
import 'main.dart';
import 'qr_resim.dart';
import 'sifreli_metin.dart';
import 'totp.dart';

class AyarlarPage extends StatefulWidget {
  const AyarlarPage({super.key, required this.keyCount, required this.onConnect});

  /// Telefondaki anahtar sayısı
  final int keyCount;

  /// Anahtarları okula bağlar; bağlanan anahtar sayısını döner.
  final Future<int> Function(Baglanti) onConnect;

  @override
  State<AyarlarPage> createState() => _AyarlarPageState();
}

class _AyarlarPageState extends State<AyarlarPage> {
  Baglanti? _current;
  bool _busy = false;
  String? _msg;
  bool _ok = false;

  @override
  void initState() {
    super.initState();
    KeyStore.loadBaglanti().then((b) {
      if (mounted) setState(() => _current = b);
    });
  }

  void _show(bool ok, String msg) {
    if (!mounted) return;
    setState(() {
      _busy = false;
      _ok = ok;
      _msg = msg;
    });
  }

  Future<void> _connect(Baglanti b) async {
    setState(() {
      _busy = true;
      _msg = null;
    });
    final int n;
    try {
      n = await widget.onConnect(b);
      // Yanlış ya da ulaşılamayan bir veritabanı kayıtlı bağlantının yerine geçmesin.
      await KeyStore.saveBaglanti(b);
    } catch (e) {
      _show(false, tr('Okula bağlanılamadı: {hata}', {'hata': e}));
      return;
    }
    if (mounted) setState(() => _current = b);
    if (widget.keyCount == 0) {
      _show(true, tr('Bulut ayarları kaydedildi. Şimdi "Anahtar ekle" ile size verilen anahtarı ekleyin.'));
    } else if (n == 0) {
      _show(false, tr('Bulut ayarları kaydedildi, ama bu telefondaki anahtarlar okulda bulunamadı. Yönetim panelinin açık olduğundan emin olup yeniden okutun.'));
    } else {
      _show(true, tr('Bulut ayarları alındı, {n} anahtar okula bağlandı.', {'n': n}));
    }
  }

  Future<void> _scan() async {
    final b = await Navigator.push<Baglanti>(
      context,
      MaterialPageRoute(
        builder: (_) => ScanPage<Baglanti>(
          parse: parseBaglantiUri,
          title: tr('Bağlantı QR kodunu okut'),
          help: tr('Yönetim panelinde Ayarlar → Mobil → "Bağlantı QR kodunu göster" ile açılan kodu çerçeveye alın.'),
          wrong: tr('Bu bir bağlantı kodu değil. Panelde Ayarlar → Mobil bölümündeki QR kodu okutun.'),
        ),
      ),
    );
    if (b != null && mounted) await _connect(b);
  }

  Future<void> _fromText() async {
    final b = await showDialog<Baglanti>(
      context: context,
      builder: (_) => SifreliMetinDialog<Baglanti>(
        parse: parseBaglantiUri,
        wrong: tr('Bu metin okul bağlantısı değil. Anahtar metnini ana ekrandaki "Anahtar ekle" ile ekleyin.'),
      ),
    );
    if (b != null && mounted) await _connect(b);
  }

  Future<void> _fromImage() async {
    final List<String> texts;
    try {
      final img = await ImagePicker().pickImage(source: ImageSource.gallery, requestFullMetadata: false);
      if (img == null || !mounted) return;
      setState(() {
        _busy = true;
        _msg = null;
      });
      texts = await decodeQrImage(img.path);
    } catch (e) {
      _show(false, '$e');
      return;
    }
    final b = texts.map(parseBaglantiUri).nonNulls.firstOrNull;
    if (b == null) {
      _show(false, tr('Resimde bağlantı QR kodu bulunamadı.'));
    } else if (mounted) {
      await _connect(b);
    }
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final current = _current;
    return Scaffold(
      appBar: AppBar(title: Text(tr('Ayarlar'))),
      body: ListView(
        padding: const EdgeInsets.all(16),
        children: [
          Text(tr('Okulun bulut bağlantısı'), style: theme.textTheme.titleMedium),
          const SizedBox(height: 8),
          Text(
            current == null
                ? tr('Bağlantı QR kodu henüz okutulmadı.')
                : tr('Kayıtlı veritabanı: {adres}', {'adres': current.vt}),
          ),
          const SizedBox(height: 8),
          Text(
            tr('Okul veritabanını değiştirdiğinde paneldeki bağlantı QR kodunu okutun. Telefondaki anahtarlarınız '
                'kendiliğinden yeni ayarlarla bağlanır.'),
            style: theme.textTheme.bodySmall,
          ),
          const SizedBox(height: 12),
          FilledButton.icon(
            onPressed: _busy ? null : _scan,
            icon: const Icon(Icons.qr_code_scanner),
            label: Text(tr('Bağlantı QR kodunu okut')),
          ),
          const SizedBox(height: 8),
          OutlinedButton.icon(
            onPressed: _busy ? null : _fromImage,
            icon: const Icon(Icons.image_outlined),
            label: Text(tr('QR kod resmi yükle')),
          ),
          const SizedBox(height: 8),
          OutlinedButton.icon(
            onPressed: _busy ? null : _fromText,
            icon: const Icon(Icons.enhanced_encryption_outlined),
            label: Text(tr('Şifreli metinle ekle')),
          ),
          if (_busy) const Padding(padding: EdgeInsets.only(top: 16), child: LinearProgressIndicator()),
          if (_msg != null)
            Padding(
              padding: const EdgeInsets.only(top: 16),
              child: Text(_msg!, style: TextStyle(color: _ok ? theme.colorScheme.primary : theme.colorScheme.error)),
            ),
          const Divider(height: 40),
          ListTile(
            contentPadding: EdgeInsets.zero,
            leading: const Icon(Icons.language),
            title: Text(tr('Dil')),
            onTap: () => showLanguageDialog(context),
          ),
          ListTile(
            contentPadding: EdgeInsets.zero,
            leading: const Icon(Icons.info_outline),
            title: Text(tr('Hakkında')),
            onTap: () => showAboutPage(context),
          ),
        ],
      ),
    );
  }
}

// QR kod yerine gönderilen şifreli metin (bkz. common/src/sifreli_metin.rs, birebir aynı biçim): panelin ürettiği
// metin ve ayrı gönderilen parola girilince anahtar ya da okul bağlantısı telefona eklenir.

import 'dart:convert';

import 'package:cryptography/cryptography.dart';
import 'package:flutter/material.dart';

import 'bulut_sifre.dart';
import 'i18n.dart';
import 'totp.dart';

const _aad = 'kilitx-metin-v1';
final _pattern = RegExp(r'KILITX1\.([A-Za-z0-9_-]+)');

/// Metindeki bağlantıyı (`labkilit://...`) çözer. Metin, mesajın içinde başka yazılarla birlikte olabilir.
/// Biçim bozuksa ya da parola yanlışsa `FormatException`.
Future<String> sifreliMetniAc(String metin, String parola) async {
  final m = _pattern.firstMatch(metin);
  if (m == null) throw FormatException(tr('Metin eksik ya da KilitX\'e ait değil. "KILITX1." ile başlayan metnin tamamını yapıştırın.'));
  final bozuk = FormatException(tr('Parola yanlış ya da metin eksik kopyalanmış.'));
  final List<int> raw;
  try {
    raw = base64Url.decode(base64Url.normalize(m.group(1)!));
  } on FormatException {
    throw bozuk;
  }
  if (raw.length < 16 + 12 + 16) throw bozuk;
  final key = await Pbkdf2(macAlgorithm: Hmac.sha256(), iterations: 100000, bits: 256)
      .deriveKey(secretKey: SecretKey(utf8.encode(upperInput(parola))), nonce: raw.sublist(0, 16));
  try {
    return utf8.decode(await openBytes(await key.extractBytes(), raw.sublist(16, 28), _aad, raw.sublist(28)));
  } on FormatException {
    throw bozuk;
  }
}

/// Şifreli metin ve parola sorar; `parse` çözülen bağlantıyı tanırsa pencere onun sonucuyla kapanır.
class SifreliMetinDialog<T extends Object> extends StatefulWidget {
  const SifreliMetinDialog({super.key, required this.parse, required this.wrong});
  final T? Function(String) parse;

  /// Metin çözüldü ama beklenen türde değil
  final String wrong;

  @override
  State<SifreliMetinDialog<T>> createState() => _SifreliMetinDialogState<T>();
}

class _SifreliMetinDialogState<T extends Object> extends State<SifreliMetinDialog<T>> {
  final _text = TextEditingController();
  final _password = TextEditingController();
  bool _busy = false;
  String? _error;

  @override
  void dispose() {
    _text.dispose();
    _password.dispose();
    super.dispose();
  }

  Future<void> _open() async {
    setState(() {
      _busy = true;
      _error = null;
    });
    String? error;
    T? value;
    try {
      value = widget.parse(await sifreliMetniAc(_text.text, _password.text));
      if (value == null) error = widget.wrong;
    } on FormatException catch (e) {
      error = e.message;
    }
    if (!mounted) return;
    if (value != null) {
      Navigator.pop(context, value);
      return;
    }
    setState(() {
      _busy = false;
      _error = error;
    });
  }

  @override
  Widget build(BuildContext context) {
    final ready = !_busy && _text.text.trim().isNotEmpty && upperInput(_password.text).isNotEmpty;
    return AlertDialog(
      title: Text(tr('Şifreli metinle ekle')),
      content: SingleChildScrollView(
        child: Column(mainAxisSize: MainAxisSize.min, children: [
          Text(
            tr('Yönetim panelinde QR kodun altındaki "Şifreli metin oluştur" ile üretilen metni ve parolayı girin.'),
            style: Theme.of(context).textTheme.bodySmall,
          ),
          const SizedBox(height: 12),
          TextField(
            controller: _text,
            decoration: InputDecoration(labelText: tr('Şifreli metin'), hintText: 'KILITX1.…'),
            maxLines: 4,
            minLines: 2,
            autocorrect: false,
            enableSuggestions: false,
            onChanged: (_) => setState(() => _error = null),
          ),
          const SizedBox(height: 12),
          TextField(
            controller: _password,
            decoration: InputDecoration(labelText: tr('Parola'), hintText: 'ABCD-EFGH-JKLM'),
            textCapitalization: TextCapitalization.characters,
            keyboardType: TextInputType.visiblePassword,
            autocorrect: false,
            enableSuggestions: false,
            onChanged: (_) => setState(() => _error = null),
            onSubmitted: (_) {
              if (ready) _open();
            },
          ),
          if (_busy) const Padding(padding: EdgeInsets.only(top: 12), child: LinearProgressIndicator()),
          if (_error != null)
            Padding(
              padding: const EdgeInsets.only(top: 12),
              child: Text(_error!, style: TextStyle(color: Theme.of(context).colorScheme.error)),
            ),
        ]),
      ),
      actions: [
        TextButton(onPressed: () => Navigator.pop(context), child: Text(tr('Vazgeç'))),
        FilledButton(onPressed: ready ? _open : null, child: Text(tr('Ekle'))),
      ],
    );
  }
}

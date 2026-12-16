import 'package:flutter_test/flutter_test.dart';
import 'package:lab_kilit_mobil/sifreli_metin.dart';
import 'package:lab_kilit_mobil/totp.dart';

void main() {
  // common/src/sifreli_metin.rs `vector_matches_mobile` aynı metni üretir.
  const metin = 'KILITX1.AAECAwQFBgcICQoLDA0ODwABAgMEBQYHCAkKCw9kpgsm01_kdlwqFWdcj-6hqi-apE8r0KWhD0xIaSud1zSW6JjUyNnbYDUoieYpUJero3AOX_074iotBn2gduLn9SVBlLaYC-FoC5CrArjGTrul84YgamWOqDry_Jrfp_FUORw-ZlMBjiiqvxtbjmRwyHHNu_ZeFA';

  test('panelin şifreli metni açılır', () async {
    final uri = await sifreliMetniAc('Merhaba, anahtarınız: $metin kolay gelsin', 'abcd efgh jklm');
    final k = parseKeyUri(uri)!;
    expect((k.name, k.secret, k.no, k.yonetici, k.vt), ('Ali', 'ABCD-EFGH-JKLM-NPQR', 5, true, 'okulum.firebaseio.com'));
    expect(parseBaglantiUri(uri), isNull);
  });

  test('yanlış parola ve bozuk metin', () async {
    await expectLater(sifreliMetniAc(metin, 'AAAA-AAAA-AAAA'), throwsFormatException);
    await expectLater(sifreliMetniAc(metin.substring(0, 60), 'ABCD-EFGH-JKLM'), throwsFormatException);
    await expectLater(sifreliMetniAc('merhaba', 'ABCD-EFGH-JKLM'), throwsFormatException);
  });
}

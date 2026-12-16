import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:lab_kilit_mobil/oynat.dart';

void main() {
  test('dosya türleri (common/src/oynat.rs ile aynı)', () {
    expect(isAudio('Şarkı.MP3'), isTrue);
    expect(isPlayable('klip.MP4'), isTrue);
    expect(isAudio('klip.mp4'), isFalse);
    expect(isPlayable('belge.pdf'), isFalse);
    expect(isPlayable('mp3'), isFalse);
  });

  // common/src/bulut.rs `play_commands_from_phone` aynı metinleri çözer.
  test('oynatma komutları', () {
    expect(
      jsonEncode(oynatKomutu(
        hedef: '10-A',
        bilgisayarlar: ['pc1'],
        oge: {'no': 0, 'ad': 'a.mp3', 'boyut': 10, 'etiket': ''},
        tamEkran: true,
        ses: 80,
        tekrar: false,
        kapatilabilir: false,
        bulut: {'yukleme': '1765180000000abcdef', 'parca': 1, 'ozet': 'ab'},
      )),
      '{"tur":"oynat","grup":"10-A","bilgisayarlar":["pc1"],"oge":{"no":0,"ad":"a.mp3","boyut":10,"etiket":""},'
      '"ayar":{"tam_ekran":true,"ses":80,"tekrar":false,"kapatilabilir":false},'
      '"bulut":{"yukleme":"1765180000000abcdef","parca":1,"ozet":"ab"}}',
    );
    expect(
      jsonEncode(oynaticiKomutu('10-A', [], {'ad': 'ses', 'duzey': 40})),
      '{"tur":"oynatici","grup":"10-A","bilgisayarlar":[],"islem":{"ad":"ses","duzey":40}}',
    );
  });
}

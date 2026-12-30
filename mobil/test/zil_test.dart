// Zil ayarları: seçilebilen melodiler (hazır olanlar common/src/bell.rs ile aynı kimlikte).

import 'package:flutter_test/flutter_test.dart';
import 'package:lab_kilit_mobil/yonetim.dart';

void main() {
  test('hazır ve yüklenmiş melodiler listelenir', () {
    expect(zilMelodileri({}).keys, ['klasik', 'ding-dong', 'gong', 'yukselen', 'elise', 'nese']);
    final m = zilMelodileri({
      'melodies': [
        {'dosya': '12.mp3', 'ad': 'Okul Marşı', 'boyut': 5},
        {'ad': 'bozuk'},
      ],
    });
    expect(m.length, 7);
    expect(m['dosya:12.mp3'], '🎵 Okul Marşı');
  });
}

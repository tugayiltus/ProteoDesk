import 'package:proteodesk/desktop/pages/desktop_setting_page.dart';
import 'package:proteodesk/generated_bridge.dart';
import 'package:proteodesk/models/platform_model.dart';
import 'package:flutter_test/flutter_test.dart';

class _Binding extends Fake implements ProteodeskImpl {
  final String sources;
  _Binding(this.sources);

  @override
  String mainSupportedInputSource({dynamic hint}) => sources;
}

void main() {
  test('Keyboard mode is hidden when only Input source 2 is available', () {
    const source1 = '["Input source 1","input_source_1_tip"]';
    const source2 = '["Input source 2","input_source_2_tip"]';
    platformFFI.setBindingForTesting(_Binding('[$source2]'));
    expect(shouldShowKeyboardModeSetting(), isFalse);

    platformFFI.setBindingForTesting(_Binding('[$source1]'));
    expect(shouldShowKeyboardModeSetting(), isTrue);

    platformFFI.setBindingForTesting(_Binding('[$source1,$source2]'));
    expect(shouldShowKeyboardModeSetting(), isTrue);
  });
}

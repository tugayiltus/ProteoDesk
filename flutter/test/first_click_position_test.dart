import 'dart:convert';
import 'dart:math';

import 'package:flutter/material.dart';
import 'package:flutter_hbb/common.dart' show SessionID;
import 'package:flutter_hbb/generated_bridge.dart';
import 'package:flutter_hbb/models/input_model.dart';
import 'package:flutter_hbb/models/model.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:uuid/uuid.dart';

class _Binding extends Fake implements RustdeskImpl {
  final sent = <(String, String, String)>[];

  @override
  Future<void> sessionSendMouse(
      {required SessionID sessionId, required String msg, dynamic hint}) async {
    final event = jsonDecode(msg);
    sent.add((event['type'], event['x'], event['y']));
  }
}

class _Cursor extends Fake implements CursorModel {
  @override
  bool gotMouseControl = true;
  @override
  bool get isPeerControlProtected => false;
}

class _Canvas extends Fake implements CanvasModel {
  @override
  ScrollStyle get scrollStyle => ScrollStyle.scrollauto;
}

class _Session extends Fake implements FFI {
  @override
  final String id = 'test-peer';
  @override
  final SessionID sessionId = const Uuid().v4obj();
  @override
  late final FfiModel ffiModel = FfiModel(WeakReference(this));
  @override
  final CursorModel cursorModel = _Cursor();
  @override
  final CanvasModel canvasModel = _Canvas();
  @override
  ConnType connType = ConnType.defaultConn;
}

/// The position in the window is the position on the peer.
class _Input extends InputModel {
  _Input(super.parent);

  @override
  Point? handlePointerDevicePos(
    String kind,
    double x,
    double y,
    bool isMove,
    String evtType, {
    bool onExit = false,
    int buttons = 1,
    bool moveCanvas = true,
    bool edgeScroll = false,
  }) =>
      Point(x, y);
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  late _Session session;
  late _Binding binding;
  late _Input input;

  setUp(() {
    session = _Session();
    binding = _Binding();
    platformFFI.setBindingForTesting(binding);
    input = _Input(WeakReference(session));
  });

  tearDown(() {
    input.disposeRelativeMouseMode();
    session.ffiModel.dispose();
  });

  void press() =>
      input.handleMouse({'type': 'mousedown', 'buttons': 1}, Offset(250, 200));

  test('the first click has its position after a move of the client itself', () {
    input.refreshMousePos();
    press();
    press();
    expect(binding.sent, [
      ('', '0', '0'),
      ('', '250', '200'),
      ('down', '0', '0'),
      ('down', '0', '0'),
    ]);
  });

  test('a click after a move of the user sends no second move', () {
    input.handleMouse({'type': 'mousemove', 'buttons': 0}, Offset(250, 200));
    press();
    expect(binding.sent, [('', '250', '200'), ('down', '0', '0')]);
  });
}

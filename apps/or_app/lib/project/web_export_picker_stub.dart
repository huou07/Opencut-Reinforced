import 'project_file_picker.dart';

/// A native host has no browser picker: this arm is never reached because the
/// only caller decides on `kIsWeb`, and it throws rather than returning a picker
/// that would behave differently from the desktop one.
ProjectFilePicker createWebExportPicker() =>
    throw UnsupportedError('a browser file picker on a native host');

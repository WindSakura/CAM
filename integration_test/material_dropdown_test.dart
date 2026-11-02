import 'package:integration_test/integration_test.dart';

import '../test/workspace_dropdown_test.dart' as dropdown;

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  dropdown.registerDropdownTests(capture: true);
}

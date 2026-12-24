import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/project/remote_project_gateway.dart';

class _Transport implements RemoteProjectTransport {
  _Transport(this.routes);

  final Map<String, Map<String, Object?>> routes;
  final List<(String, Map<String, Object?>)> posts = [];
  final List<String> gets = [];

  @override
  Future<Map<String, Object?>> get(String path) async {
    gets.add(path);
    return routes[path] ?? const {};
  }

  @override
  Future<Map<String, Object?>> post(
    String path,
    Map<String, Object?> body,
  ) async {
    posts.add((path, body));
    if (path == '/api/query') {
      final query = (body['request'] as Map<String, Object?>)['query_id'];
      return {
        'kind': 'query',
        'result': {
          'project_id': 'p',
          'project_instance_id': 'i',
          'project_revision': 4,
          if (query == 'project.shaders')
            'project_shaders': [
              {'id': 's1', 'name': 'warm', 'source': '@fragment fn shade() {}'},
            ],
        },
      };
    }
    if (path == '/api/command') {
      return {
        'kind': 'command',
        'result': {
          'project_id': 'p',
          'project_instance_id': 'i',
          'after_revision': 5,
          'succeeded': true,
        },
      };
    }
    return routes[path] ?? const {};
  }

  @override
  Stream<Map<String, Object?>> events() =>
      const Stream<Map<String, Object?>>.empty();
}

RemoteProjectGateway _gateway(_Transport transport) => RemoteProjectGateway(
  transport: transport,
  projectId: 'p',
  projectInstanceId: 'i',
  revision: 4,
);

Map<String, Map<String, Object?>> _baseRoutes() => {
  '/api/luts': {
    'luts': [
      {'name': 'warm', 'size': 33, 'is_3d': true},
    ],
  },
  '/api/luts/import': {
    'ok': true,
    'code': '',
    'message': 'Added warm',
    'name': 'warm',
    'size': 33,
    'is_3d': true,
  },
  '/api/luts/remove': {'removed': true},
  '/api/effects/transitions': {
    'presets': [
      {
        'name': 'Whip in',
        'slug': 'whip-in',
        'kind': 'whip_pan',
        'kind_label': 'Whip pan',
        'duration_numerator': 1,
        'duration_denominator': 2,
        'easing': 2,
        'easing_label': 'Settling',
        'summary': 'Whip pan',
        'side': 'incoming',
        'side_label': 'Incoming',
        'licence': 'CC BY 4.0',
        'needs_credit': true,
        'commercial_use': true,
        'author': 'A',
        'origin': 'O',
        'source': 'S',
        'attribution': 'A (CC BY 4.0)',
      },
    ],
  },
  '/api/effects/transitions/save': {
    'ok': true,
    'code': '',
    'message': 'Saved Whip in',
    'file': '/tmp/preset.json',
  },
  '/api/effects/transitions/delete': {'deleted': true},
};

void main() {
  test('the browser session exposes LUT listing, import and removal', () async {
    final transport = _Transport(_baseRoutes());
    final gateway = _gateway(transport);
    final session = RemoteProjectSession(gateway);

    expect(await session.listLuts(), ['warm']);
    final imported = await session.importLut(
      path: '/tmp/warm.cube',
      name: 'house',
    );
    expect(imported.ok, isTrue);
    expect(imported.is3d, isTrue);
    expect(imported.name, 'warm');
    expect(await session.removeLut('warm'), isTrue);

    expect(transport.gets, contains('/api/luts'));
    expect(transport.posts.last.$1, '/api/luts/remove');
    expect(transport.posts.last.$2, {'name': 'warm'});
  });

  test('the browser session exposes saved transition presets', () async {
    final transport = _Transport(_baseRoutes());
    final gateway = _gateway(transport);
    final session = RemoteProjectSession(gateway);

    final presets = await session.listTransitionPresets();
    expect(presets, hasLength(1));
    expect(presets.single.name, 'Whip in');
    expect(presets.single.easing, ProjectTimelineTransitionEasing.settling);
    expect(presets.single.side, ProjectTransitionSide.incoming);
    expect(presets.single.duration.canonical, '1/2');

    final saved = await session.saveTransitionPreset(
      trackId: 't',
      clipId: 'c',
      name: 'Whip in',
      outgoing: false,
      licence: const ProjectPresetLicence(licence: 'CC BY 4.0', author: 'A'),
    );
    expect(saved.ok, isTrue);
    expect(transport.posts.last.$1, '/api/effects/transitions/save');
    expect(await session.deleteTransitionPreset('Whip in'), isTrue);
  });

  test(
    'shader authoring uses the shared application query and command door',
    () async {
      final transport = _Transport(_baseRoutes());
      final gateway = _gateway(transport);
      final session = RemoteProjectSession(gateway);
      final project = ProjectReadModel(
        projectId: 'p',
        projectInstanceId: 'i',
        revision: BigInt.zero,
        name: 'Test',
        dirty: false,
        descriptorPath: '/tmp/test.orproj',
      );

      final shaders = await session.listShaders();
      expect(shaders.single.name, 'warm');
      expect(shaders.single.source, contains('shade'));

      final added = await session.addShader(
        session,
        project,
        name: 'look',
        source: '@fragment fn shade() {}',
      );
      expect(added.succeeded, isTrue);
      final add = transport.posts.last;
      expect(add.$1, '/api/command');
      expect(
        ((add.$2['request']! as Map<String, Object?>)['command_id']),
        'shader.add',
      );

      final removed = await session.removeShader(
        session,
        project,
        shaderId: 's1',
      );
      expect(removed.succeeded, isTrue);
      expect(
        ((transport.posts.last.$2['request']!
            as Map<String, Object?>)['command_id']),
        'shader.remove',
      );
    },
  );
}

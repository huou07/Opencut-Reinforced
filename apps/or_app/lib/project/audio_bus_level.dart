import 'project_gateway.dart';

/// A gateway that can set a group's own fader/pan without replacing its stages.
abstract interface class TimelineBusLevelGateway {
  Future<ProjectBusResult> setTimelineBusLevel(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String busId,
    required int gainMillidecibels,
    required int panBasisPoints,
  });
}

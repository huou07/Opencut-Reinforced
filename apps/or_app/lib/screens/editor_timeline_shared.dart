import 'package:flutter/material.dart';

import '../design/or_spacing.dart';
import '../project/project_gateway.dart';

/// Pure timeline helpers shared by the panel and its dialog surfaces: unit
/// conversion, the exact-rational field they all use, and the ordering
/// comparison. Track labelling lives in `support/timeline_labels.dart` because
/// the music dialog, which is under `production/`, names tracks too.

int compareProjectRational(
  ProjectRationalTime left,
  ProjectRationalTime right,
) => (left.numerator * BigInt.from(right.denominator)).compareTo(
  right.numerator * BigInt.from(left.denominator),
);

class ExactRationalField extends StatelessWidget {
  const ExactRationalField({
    super.key,
    required this.fieldKey,
    required this.label,
    required this.controller,
    required this.onChanged,
  });

  final Key fieldKey;
  final String label;
  final TextEditingController controller;
  final VoidCallback onChanged;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(top: OrSpacing.x2),
    child: TextField(
      key: fieldKey,
      controller: controller,
      onChanged: (_) => onChanged(),
      keyboardType: TextInputType.text,
      decoration: InputDecoration(
        labelText: label,
        hintText: 'NUM/DEN',
        isDense: true,
      ),
    ),
  );
}

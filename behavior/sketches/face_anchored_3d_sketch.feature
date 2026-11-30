@sketches @cad @associativity
Feature: Face-Anchored 3D Sketches and Spindle Axis Alignment
  As a CNC Machinist
  I want a 2D sketch anchored to a planar CAD face to align with that face and rebind on model reload, while rejecting sketches misaligned with the setup spindle axis
  So that 2D features placed on 3D faces track design revisions safely and never machine off-axis planes

  Scenario: Anchoring a 2D sketch to a planar CAD face aligns it with the face and rebinds when a revised STEP model is loaded
    Given a project with an imported STEP model and a 2D sketch anchored to its top planar face
    When I reload a revised STEP model whose top planar face height has changed
    Then the face-anchored sketch rebinds to the revised top planar face
    And the sketch plane aligns with the revised planar face height and orientation

  Scenario: Selecting a face-anchored sketch whose plane is not aligned with the setup spindle axis is rejected with a clear error
    Given a project with an imported STEP model and a 2D sketch anchored to a side planar face perpendicular to the setup spindle axis
    When I attempt to extract machinable features from the misaligned face-anchored sketch for the setup
    Then the feature selection is rejected with a clear spindle-axis alignment error

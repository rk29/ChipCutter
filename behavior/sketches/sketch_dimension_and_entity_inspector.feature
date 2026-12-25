@sketches @measurement
Feature: 2D Sketch Dimension, Entity, and Topology Inspector
  As a CNC Machinist
  I want to inspect evaluated 2D sketch entities, bolt-circle hole centers, typography properties, closed regions with inner islands, face-anchored plane coordinates, and inter-entity distances
  So that I can verify imported artwork and parametric sketches before creating 2.5D toolpaths

  @ignore
  Scenario: Sketch inspector reports bolt-circle hole count, bolt-circle radius, and individual hole diameter
    Given a variable "bcd" with an arbitrary value between 24.0 and 48.0
    And a variable "hole_dia" with an arbitrary value between 4.0 and 8.0
    And a variable "hole_count" with an arbitrary integer between 4 and 8
    And a pure-2D project with a parametric sketch containing a $hole_count-hole bolt circle of diameter $bcd mm and hole diameter $hole_dia mm
    When I inspect the active 2D sketch
    Then I expect that inspected sketch bolt-circle hole count is $hole_count
    And I expect that inspected sketch bolt-circle radius is between $(bcd / 2 - 0.05) and $(bcd / 2 + 0.05) mm
    And I expect that inspected sketch hole diameter is between $(hole_dia - 0.05) and $(hole_dia + 0.05) mm

  @ignore
  Scenario: Sketch inspector reports single-line engraving cap height, stroke mode, and mirrored text orientation
    Given a variable "cap_height" with an arbitrary value between 10.0 and 24.0
    And a pure-2D project with a sketch containing mirrored single-line engraving text of cap height $cap_height mm
    When I inspect the active 2D sketch
    Then I expect that inspected sketch text cap height is between $(cap_height - 0.25) and $(cap_height + 0.25) mm
    And the inspected sketch reports open single-stroke typography
    And the inspected sketch reports mirrored text orientation

  @ignore
  Scenario: Sketch inspector reports closed regions, preserved inner islands, and zero open chains after gap healing
    Given a pure-2D project with an imported DXF vector drawing containing a gap-healed outer boundary and inner island
    When I inspect the active 2D sketch
    Then I expect that inspected sketch closed region count is >= 1
    And I expect that inspected sketch inner island count is >= 1
    And I expect that inspected sketch open chain count is 0

  @ignore
  Scenario: Sketch inspector reports resolved 3D work-coordinate plane elevation and outward normal for a face-anchored sketch
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2D sketch anchored to the top planar face of the part
    When I inspect the active 2D sketch
    Then the inspected sketch reports a resolved 3D plane anchored to the selected part face
    And I expect that inspected sketch plane Z height matches the top part face Z within 0.05 mm

  @ignore
  Scenario: Measuring distance between two sketch circles reports scaled center-to-center spacing after group scaling
    Given a variable "spacing" with an arbitrary value between 12.0 and 24.0
    And a variable "scale_factor" with an arbitrary value between 1.25 and 2.0
    And a pure-2D project with a sketch containing two circles spaced $spacing mm apart scaled uniformly by $scale_factor
    When I measure the distance between the two circles in the active 2D sketch
    Then I expect that measured sketch entity distance is between $(spacing * scale_factor - 0.05) and $(spacing * scale_factor + 0.05) mm

  @ignore
  Scenario: Inspecting a non-existent sketch identifier is rejected with a sketch-not-found error
    Given a pure-2D project with an empty sketch layer
    When I submit a sketch inspection query for a non-existent sketch
    Then the sketch inspection query is rejected with a sketch-not-found error

@cam @rotary
Feature: 4th-Axis Rotary Machining Bounds, Indexed Carryover, and Validation
  As a CNC Machinist
  I want 4th-axis rotary toolpaths to honor axial, angular, and chuck keep-out limits, indexed multi-angle setups to carry remaining stock across angles, and invalid rotary configurations to be caught
  So that 4th-axis rotary jobs stay clear of the chuck, avoid redundant air cutting across index angles, and report invalid angular spans or chuck intrusions early

  Scenario: 4th-axis rotary machining stays within configured axial and angular bounds while honoring rotary chuck keep-out clearance
    Given a lobed-rotary-shaft 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And a rotary-chuck-keepout fixture
    And a rotary-2-linear operation with a ball-nose cutter
    And the operation uses explicit-axial-sector-toward-chuck
    When I generate toolpaths for the setup
    Then every rotary cutting move stays within the configured axial and angular bounds
    And every rotary move stays outside the rotary chuck keep-out clearance

  Scenario: Indexed multi-angle rotary machining carries remaining stock across sequential index angles
    Given a rotary-square-bar 3D model
    And a indexed-3-plus-1 setup with cylindrical stock
    And a 3d-adaptive operation with a flat-endmill cutter
    And the operation uses indexed-initial-angle
    And a 3d-adaptive operation with a flat-endmill cutter
    And the operation uses indexed-rest-carryover-angle
    When I generate toolpaths for the setup
    Then the subsequent indexed rotary roughing pass carries remaining stock from the preceding angle and cuts less material than without stock carryover

  Scenario: Configuring an inverted rotary angular span fails project validation
    Given a lobed-rotary-shaft 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And a rotary-chuck-keepout fixture
    And a rotary-2-linear operation with a ball-nose cutter
    And the operation uses inverted-angular-span
    When I validate the project
    Then project validation reports inverted-rotary-angular-span CAM error

  Scenario: Wrapping geometry intruding into the rotary chuck produces a project validation warning
    Given a lobed-rotary-shaft 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And a rotary-chuck-keepout fixture
    And a 2d-contour operation with a ball-nose cutter
    And the operation uses wrapped-chuck-intrusion
    When I validate the project
    Then project validation reports a wrapped-chuck-intrusion CAM warning

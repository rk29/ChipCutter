@cam @rotary
Feature: 4th-Axis Rotary Machining Bounds, Indexed Carryover, and Validation
  As a CNC Machinist
  I want 4th-axis rotary toolpaths to honor axial, angular, and chuck keep-out limits, indexed multi-angle setups to carry remaining stock across angles, and invalid rotary configurations to be caught
  So that 4th-axis rotary jobs stay clear of the chuck, avoid redundant air cutting across index angles, and report invalid angular spans or chuck intrusions early

  Scenario: 4th-axis rotary machining stays within configured axial and angular bounds while honoring rotary chuck keep-out clearance
    Given a 4th-axis rotary setup with a 3D shaft inside cylindrical stock and a rotary chuck keep-out zone
    And a 4th-axis rotary surfacing operation configured with explicit axial bounds and a partial angular span extending toward the chuck
    When I generate toolpaths for the setup
    Then every rotary cutting move stays within the configured axial and angular bounds
    And every rotary move stays outside the rotary chuck keep-out clearance

  Scenario: Indexed multi-angle rotary machining carries remaining stock across sequential index angles
    Given a 4th-axis rotary setup with a 3D bar inside cylindrical stock and sequential indexed roughing operations at distinct rotary angles with rest machining enabled
    When I generate toolpaths for the setup
    Then the subsequent indexed rotary roughing pass carries remaining stock from the preceding angle and cuts less material than without stock carryover

  Scenario: Configuring an inverted rotary angular span fails validation and wrapped geometry intruding into the rotary chuck produces a warning
    Given a 4th-axis rotary setup containing a rotary operation with an inverted angular span and a wrapped 2D operation intruding into the rotary chuck keep-out zone
    When I validate the project
    Then validation fails with an error for the inverted rotary angular span
    And validation emits a warning that the wrapped geometry intrudes into the rotary chuck keep-out zone

@cam @tools
Feature: Tool Library Feeds, Speeds, and Fusion 360 Import
  As a CNC Machinist
  I want coupled feeds-and-speeds calculations and reliable Fusion 360 tool library import
  So that cutting parameters stay physically consistent and external tool libraries load safely

  Scenario: Coupled feeds-and-speeds calculations update spindle speed, feedrate, chipload, and radial chip thinning accurately
    Given a cutting tool preset with a generated cutter diameter, flute count, surface speed, and target chipload
    When I update the preset surface speed, spindle speed, chipload, feedrate, and radial stepover below half the cutter diameter
    Then the coupled spindle speed, surface speed, feedrate, and chipload obey exact cutting kinematics
    And radial chip thinning reports the thinned chip ratio and a higher compensated feedrate within safe limits

  Scenario: Importing a Fusion 360 tool library converts supported cutters and presets while warning on unsupported tool types
    Given a Fusion 360 tool library archive containing supported metric and inch cutters with presets alongside an unsupported tool type
    When I import the Fusion 360 tool library
    Then every supported cutter and cutting preset is converted accurately to canonical millimeter dimensions
    And the import report includes a warning for the unsupported tool type without failing the import

  Scenario: Importing a malformed or path-traversal Fusion 360 tool archive is rejected with a clear error
    Given a malformed Fusion 360 tool library file and a Fusion 360 tool archive containing an unsafe path-traversal entry
    When I attempt to import the malformed Fusion 360 tool library
    And I attempt to import the path-traversal Fusion 360 tool archive
    Then importing the malformed file fails with a clear syntax or archive error
    And importing the path-traversal archive is rejected with an unsafe archive entry error

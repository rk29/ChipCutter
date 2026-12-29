@cam @tools
Feature: Tool Library Feeds, Speeds, and Fusion 360 Import
  As a CNC Machinist
  I want coupled feeds-and-speeds calculations and reliable Fusion 360 tool library import
  So that cutting parameters stay physically consistent and external tool libraries load safely

  Scenario: Coupled feeds-and-speeds updates obey exact RPM, surface speed, chipload, and feedrate reciprocity
    Given a variable "diam" with an arbitrary value between 3 and 12
    And a variable "flutes" with an arbitrary integer between 2 and 6
    And a variable "vc" with an arbitrary value between 100 and 260
    And a variable "fz" with an arbitrary value between 0.015 and 0.055
    And a cutting tool preset with diameter $diam mm, $flutes flutes, surface speed $vc m/min, and chipload $fz mm/tooth
    When I recalculate coupled cutting speeds across speed and feed edits
    Then the coupled spindle speed, surface speed, feedrate, and chipload obey exact cutting kinematics

  Scenario: Radial stepover below half the cutter diameter reports chip thinning and boosts compensated feedrate within safe limits
    Given a variable "diam" with an arbitrary value between 3 and 12
    And a variable "flutes" with an arbitrary integer between 2 and 6
    And a variable "vc" with an arbitrary value between 100 and 260
    And a variable "fz" with an arbitrary value between 0.015 and 0.055
    And a cutting tool preset with diameter $diam mm, $flutes flutes, surface speed $vc m/min, and chipload $fz mm/tooth
    When I evaluate radial chip thinning for a stepover below half of diameter $diam mm
    Then radial chip thinning reports the thinned chip ratio and a higher compensated feedrate within safe limits

  Scenario: Importing a Fusion 360 tool library converts supported metric and inch cutters and presets to canonical millimeters
    Given a Fusion 360 tool library archive containing supported metric and inch cutters with presets alongside an unsupported tool type
    When I import the fusion-360-tool-library
    Then all 5 supported Fusion 360 cutters convert to exact canonical millimeter dimensions
    And all 2 imported Fusion 360 presets preserve exact cutting parameters
    And the import report includes a warning for the unsupported tool type without failing the import

  Scenario Outline: Importing an invalid Fusion 360 tool archive fails with the expected archive error
    Given a <archive_fault> Fusion 360 tool archive on disk
    When I attempt to import the invalid Fusion 360 tool archive
    Then Fusion 360 tool import fails with a <error_kind> error

    Examples:
      | archive_fault          | error_kind                |
      | malformed-archive      | archive-parse-error       |
      | path-traversal-archive | unsafe-archive-path-error |

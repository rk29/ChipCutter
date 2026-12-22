@cam @tools
Feature: Tapered Cutting Tool Geometry, Validation, Imports, and 3D Steep-Wall Protection
  As a CNC Machinist
  I want to author, validate, import, and machine with tapered ball-nose cutters and narrow engraving bits using one consistent physical cutter profile
  So that 3D surfacing protects steep walls, Fusion 360 imports preserve exact taper angles and tip diameters, and built-in machine libraries include real engraving and tapered ball-nose tools

  @ignore
  Scenario: Authoring a tapered ball-nose cutter preserves randomized tip diameter, taper angle, and flute length
    Given a variable "tip_dia" with an arbitrary value between 0.4 and 1.2
    And a variable "taper_deg" with an arbitrary value between 2.0 and 10.0
    And a variable "flute_len" with an arbitrary value between 10.0 and 20.0
    And a new empty project
    When I add a tapered-ball-nose cutter with tip diameter $tip_dia mm, taper angle $taper_deg degrees, and flute length $flute_len mm
    Then the added project tool is a tapered-ball-nose cutter
    And the added project tool has tip diameter $tip_dia mm
    And the added project tool has taper angle $taper_deg degrees
    And the added project tool derived upper cutting diameter exceeds $tip_dia mm and stays at or below its shank diameter

  @ignore
  Scenario Outline: Validating an invalid tapered ball-nose cutter rejects the <fault> defect
    Given a new empty project
    When I attempt to add a tapered-ball-nose cutter with the <fault> defect
    Then tool validation rejects the tapered-ball-nose cutter with the <fault> error

    Examples:
      | fault                    |
      | zero-tip-diameter        |
      | taper-angle-out-of-range |
      | tip-wider-than-shank     |

  @ignore
  Scenario Outline: Importing a Fusion 360 <fusion_kind> cutter preserves randomized tip diameter and taper half-angle
    Given a variable "tip_dia" with an arbitrary value between 0.1 and 0.5
    And a variable "half_angle" with an arbitrary value between 3.0 and 15.0
    And a Fusion 360 tool library file defining a <fusion_kind> cutter with tip diameter $tip_dia mm and taper half-angle $half_angle degrees
    When I import the Fusion 360 tool library
    Then the imported cutter has kind <expected_kind>
    And the imported cutter has tip diameter $tip_dia mm
    And the imported cutter preserves taper half-angle $half_angle degrees

    Examples:
      | fusion_kind       | expected_kind     |
      | tapered-ball-nose | tapered-ball-nose |
      | engraving-v-bit   | chamfer-mill      |

  @ignore
  Scenario: 3D surface finishing with a tapered ball-nose cutter protects steep walls from upper-cone gouging
    Given a variable "taper_deg" with an arbitrary value between 4.0 and 12.0
    And a stepped-boss-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a parallel-3d operation with a tapered-ball-nose cutter at $taper_deg degrees taper
    When I generate toolpaths for the setup
    Then the 3D finishing toolpath produces positive cutting passes
    And no tapered ball-nose cutting pass gouges the vertical boss walls beyond tolerance

  @ignore
  Scenario: Built-in Makera Carvera tool catalog includes the 20-degree engraving bit and 5-degree tapered ball-nose cutter
    Given the built-in Makera Carvera machine profile
    When I inspect the preferred tools for the active machine
    Then the preferred tool catalog includes a 20 degree engraving bit with 0.1 mm tip diameter
    And the preferred tool catalog includes a 5 degree tapered ball-nose cutter

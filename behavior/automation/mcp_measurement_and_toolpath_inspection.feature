@automation
Feature: Local Automation CAD Measurement Targets and Toolpath Inspection
  As a CNC Machinist
  I want local automation to measure B-Rep edges, vertices, mesh points, and sketch entity pairs and to inspect generated toolpath metrics
  So that automated CAM checks can verify exact part geometry and toolpath bounds programmatically

  Scenario Outline: Local automation measures CAD geometry across single and paired targets
    Given an imported STEP model containing parallel cylindrical bores with generated diameters and spacing
    And a 3-axis setup with exact-model-box stock
    And a variable "sk_dx" with an arbitrary value between 18 and 42
    And an automation sketch with two circles separated by $sk_dx mm along X
    When I measure CAD target <target> through local automation
    Then local automation CAD measurement returns finite geometry values for target <target>

    Examples:
      | target      |
      | edge        |
      | edges       |
      | vertex      |
      | vertices    |
      | mesh-point  |
      | sketch-pair |

  Scenario: Local automation sketch pair measurement matches the exact randomized circle center spacing
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a variable "pitch_x" with an arbitrary value between 20 and 50
    And an automation sketch with two circles separated by $pitch_x mm along X
    When I measure CAD target sketch-pair through local automation
    Then local automation sketch pair center distance matches $pitch_x mm within 0.05 mm

  Scenario: Local automation toolpath inspection reports motion counts, Z bounds, and clearance summary
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And toolpaths have been generated for the setup
    When I inspect the generated operation toolpath through local automation
    Then local automation toolpath inspection reports positive rapid and linear motion counts
    And local automation toolpath inspection reports finite cutting Z bounds below rapid clearance

  Scenario Outline: Local automation CAD inspection summarizes external 2D and 3D assets and project model IDs
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I inspect CAD asset target <target> through local automation
    Then local automation CAD asset inspection reports positive geometry counts for <target>

    Examples:
      | target           |
      | dxf              |
      | svg              |
      | stl              |
      | project-model-id |

  Scenario: Local automation setup clearance query reports finite stock border margins
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I query setup layout clearances through local automation
    Then local automation reports finite setup stock margins

  Scenario: Local automation cutter axial profile query reports positive diameter at probed heights
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And an unused spare cutter exists in the project tool library
    When I query the primary cutter axial profile through local automation
    Then local automation reports positive cutter profile diameter at probed heights

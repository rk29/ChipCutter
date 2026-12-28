@cam @overhang
Feature: Overhang Avoidance and Cutter Reach Protection
  As a CNC Machinist
  I want 3-axis and 2.5D machining operations to detect shank reach limits, holder clearance limits, and overhanging geometry
  So that cutters avoid colliding with overhanging roofs while standard prismatic parts machine without false warnings

  Scenario: 3-axis 3d-adaptive with a wider-shank cutter warns of shank reach limits and avoids overhanging roofs
    Given a overhanging-t-flange 3D model
    And a 3-axis setup with rectangular-box stock
    And a 3d-adaptive operation with a reduced-flute-wider-shank cutter
    And simulation engine is configured to volumetric-3d
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the 3-axis operation emits a shank reach-limit warning
    And volumetric stock simulation reports zero shank-rubs
    And volumetric stock simulation reports zero critical-crashes-or-gouges

  Scenario: 3-axis 3d-waterline with a wider-shank cutter warns of shank reach limits and avoids overhanging roofs
    Given a overhanging-t-flange 3D model
    And a 3-axis setup with rectangular-box stock
    And a 3d-waterline operation with a reduced-flute-wider-shank cutter
    And stock simulation starts from the machined part solid
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the 3-axis operation emits a shank reach-limit warning
    And volumetric stock simulation reports zero shank-rubs
    And volumetric stock simulation reports zero critical-crashes-or-gouges

  Scenario: 3-axis 3d-adaptive with limited stickout warns of holder clearance limits and avoids tall overhanging roofs
    Given a tall-overhanging-t-flange 3D model
    And a 3-axis setup with extended-rectangular-box stock
    And a 3d-adaptive operation with a limited-stickout cutter
    And simulation engine is configured to volumetric-3d
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the 3-axis operation emits a holder reach-limit warning
    And volumetric stock simulation reports zero critical-crashes-or-gouges

  Scenario: 3-axis 3d-waterline with limited stickout warns of holder clearance limits and avoids tall overhanging roofs
    Given a tall-overhanging-t-flange 3D model
    And a 3-axis setup with extended-rectangular-box stock
    And a 3d-waterline operation with a limited-stickout cutter
    And stock simulation starts from the machined part solid
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the 3-axis operation emits a holder reach-limit warning
    And volumetric stock simulation reports zero critical-crashes-or-gouges

  Scenario Outline: 2.5D <op> beneath an overhanging bridge emits an overhang warning when avoidance is disabled
    Given a overhanging-bridge 3D model
    And a 3-axis setup with exact-model-box stock
    And a <op> operation with a <cutter> cutter
    And model overhang avoidance is disabled for the operation
    When I generate toolpaths for the setup
    Then toolpath generation emits a overhanging-geometry CAM warning

    Examples:
      | op         | cutter       |
      | facing     | flat-endmill |
      | 2d-pocket  | flat-endmill |
      | 2d-contour | flat-endmill |
      | drilling   | twist-drill  |

  Scenario Outline: 2.5D milling <op> beneath an overhanging bridge stays clear when overhang avoidance is enabled
    Given a overhanging-bridge 3D model
    And a 3-axis setup with exact-model-box stock
    And a <op> operation with a flat-endmill cutter
    And model overhang avoidance is enabled for the operation
    And simulation engine is configured to volumetric-3d
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the overhang-avoiding milling operation generates non-empty cutting passes
    And volumetric stock simulation reports zero target-part-gouges-or-holder-collisions

    Examples:
      | op         |
      | facing     |
      | 2d-pocket  |
      | 2d-contour |

  Scenario: 2.5D drilling beneath an overhanging bridge skips occluded holes and drills only clear holes when overhang avoidance is enabled
    Given a overhanging-bridge 3D model
    And a 3-axis setup with exact-model-box stock
    And a drilling operation with a twist-drill cutter
    And model overhang avoidance is enabled for the operation
    And simulation engine is configured to volumetric-3d
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the overhang-avoiding drilling operation skips occluded holes and drills one clear hole
    And volumetric stock simulation reports zero target-part-gouges-or-holder-collisions

  Scenario Outline: Standard non-overhanging prismatic <op> emits zero false overhang warnings
    Given a prismatic-bracket 3D model
    And a 3-axis setup with rectangular-box stock
    And a <op> operation with a <cutter> cutter
    When I generate toolpaths for the setup
    Then the standard prismatic 2.5D operation emits zero overhang warnings

    Examples:
      | op           | cutter       |
      | facing       | flat-endmill |
      | 2d-pocket    | flat-endmill |
      | 2d-contour   | flat-endmill |
      | drilling     | twist-drill  |
      | edge-chamfer | chamfer-mill |

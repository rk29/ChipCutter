@cam @overhang
Feature: Overhang Avoidance and Cutter Reach Protection
  As a CNC Machinist
  I want 3-axis and 2.5D machining operations to detect shank reach limits, holder clearance limits, and overhanging geometry
  So that cutters avoid colliding with overhanging roofs while standard prismatic parts machine without false warnings

  Scenario: 3-axis roughing and waterline operations with a wider-shank cutter warn of shank reach limits and avoid overhanging roofs
    Given a overhanging-t-flange 3D model
    And a 3-axis setup with rectangular-box stock
    And a 3d-adaptive operation with a reduced-flute-wider-shank cutter
    And a 3d-waterline operation with a reduced-flute-wider-shank cutter
    When I generate toolpaths for the setup
    And I run volumetric 3D stock simulation
    Then both 3-axis operations emit reach-limit warnings
    And volumetric stock simulation reports zero shank rubs
    And volumetric stock simulation reports zero critical crashes or gouges

  Scenario: 3-axis roughing and waterline operations with limited stickout warn of holder clearance limits and avoid tall overhanging roofs
    Given a tall-overhanging-t-flange 3D model
    And a 3-axis setup with extended-rectangular-box stock
    And a 3d-adaptive operation with a limited-stickout cutter
    And a 3d-waterline operation with a limited-stickout cutter
    When I generate toolpaths for the setup
    And I run volumetric 3D stock simulation
    Then both 3-axis operations emit reach-limit warnings
    And volumetric stock simulation reports zero critical crashes or gouges

  Scenario: 2.5D operations beneath an overhanging bridge warn by default and stay clear when overhang avoidance is enabled
    Given a overhanging-bridge 3D model
    And a 3-axis setup with exact-model-box stock
    And a facing operation with a flat-endmill cutter
    And a 2d-pocket operation with a flat-endmill cutter
    And a 2d-contour operation with a flat-endmill cutter
    And a drilling operation with a twist-drill cutter
    And the operation uses overhang-avoidance-comparison
    When I generate toolpaths for the setup
    And I run volumetric 3D stock simulation
    Then toolpath generation emits a diagnostic warning
    And the overhang-avoiding 2.5D operations generate safe passes and skip occluded holes
    And volumetric stock simulation reports zero target-part gouges or holder collisions

  Scenario: 2.5D operations on a standard non-overhanging prismatic part emit no false overhang warnings
    Given a prismatic-bracket 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And a 2d-pocket operation with a flat-endmill cutter
    And a 2d-contour operation with a flat-endmill cutter
    And a drilling operation with a twist-drill cutter
    And a edge-chamfer operation with a chamfer-mill cutter
    When I generate toolpaths for the setup
    Then none of the standard prismatic 2.5D operations emit false overhang warnings

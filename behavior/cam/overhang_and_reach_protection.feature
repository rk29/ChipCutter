@cam @overhang
Feature: Overhang Avoidance and Cutter Reach Protection
  As a CNC Machinist
  I want 3-axis and 2.5D machining operations to detect shank reach limits, holder clearance limits, and overhanging geometry
  So that cutters avoid colliding with overhanging roofs while standard prismatic parts machine without false warnings

  Scenario: 3-axis roughing and waterline operations with a wider-shank cutter warn of shank reach limits and avoid overhanging roofs
    Given a setup with an overhanging T-flange part machined by 3D Adaptive roughing and 3D waterline operations using a reduced-flute wider-shank cutter
    When I generate toolpaths for the setup
    And I run volumetric 3D stock simulation for the setup
    Then both 3-axis operations emit shank reach-limit warnings
    And volumetric stock simulation reports zero shank rubs
    And volumetric stock simulation reports zero critical collisions or gouges

  Scenario: 3-axis roughing and waterline operations with limited stickout warn of holder clearance limits and avoid tall overhanging roofs
    Given a setup with a tall overhanging T-flange part machined by 3D Adaptive roughing and 3D waterline operations using a limited-stickout cutter
    When I generate toolpaths for the setup
    And I run volumetric 3D stock simulation for the setup
    Then both 3-axis operations emit holder reach-limit warnings
    And volumetric stock simulation reports zero critical collisions or gouges

  Scenario: 2.5D operations beneath an overhanging bridge warn by default and stay clear when overhang avoidance is enabled
    Given a setup with an overhanging bridge part and lower-shelf facing, pocket, contour, and drilling operations comparing default overhang warnings against overhang avoidance
    When I generate toolpaths for the setup
    And I run volumetric 3D stock simulation for the setup
    Then the default 2.5D operations emit overhang warnings
    And the overhang-avoiding 2.5D operations generate safe passes and skip occluded holes
    And volumetric stock simulation reports zero target-part gouges or holder collisions

  Scenario: 2.5D operations on a standard non-overhanging prismatic part emit no false overhang warnings
    Given a setup with a standard non-overhanging prismatic bracket configured with facing, pocket, contour, drilling, and edge chamfering operations
    When I generate toolpaths for the setup
    Then none of the standard prismatic 2.5D operations emit false overhang warnings

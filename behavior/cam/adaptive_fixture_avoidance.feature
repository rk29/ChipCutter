@cam @adaptive @fixtures
Feature: 2D Adaptive Fixture Avoidance
  As a CNC Machinist
  I want 2D Adaptive roughing to stay clear of overlapping fixtures by the configured clearance margin
  So that the cutter does not collide with clamps or locating hardware

  Scenario: 2D Adaptive clearing respects an overlapping fixture and its clearance margin
    Given a pocketed-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a workholding-clamp-with-clearance fixture
    And a 2d-adaptive operation
    And the operation uses fixture-avoidance-clearance
    When I generate toolpaths for the setup
    Then generated cutting passes stay clear of setup fixtures
    And every rapid move traversing the fixture footprint retracts above the generated fixture clearance height

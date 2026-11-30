@cam @adaptive @fixtures
Feature: 2D Adaptive Fixture Avoidance
  As a CNC Machinist
  I want 2D Adaptive roughing to stay clear of overlapping fixtures by the configured clearance margin
  So that the cutter does not collide with clamps or locating hardware

  Scenario: 2D Adaptive clearing respects an overlapping fixture and its clearance margin
    Given a setup containing a pocketed part and a fixture overlapping the outer machining area
    And a 2D Adaptive operation configured with a positive fixture clearance margin
    When I generate toolpaths for the setup
    Then every cutting pass remains outside the fixture boundary by at least the generated clearance margin
    And every rapid move traversing the fixture footprint retracts above the generated fixture clearance height

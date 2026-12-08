@cad @measurement
Feature: CAD Bore Diameter and Center-to-Center Measurement
  As a CNC Machinist
  I want to measure cylindrical bores and center-to-center spacing between parallel bores on an imported STEP model
  So that I can verify part dimensions and hole spacing before setting up machining operations

  Scenario: Measuring a cylindrical bore reports its generated diameter within measurement tolerance
    Given an imported STEP model containing parallel cylindrical bores with generated diameters and spacing
    When I measure the target CAD geometry with the measurement tool
    Then the measurement tool reports the exact generated bore diameter within tolerance

  Scenario: Measuring a pair of parallel cylindrical bores reports their exact center-to-center spacing within measurement tolerance
    Given an imported STEP model containing parallel cylindrical bores with generated diameters and spacing
    When I measure the target CAD geometry with the measurement tool
    Then the measurement tool reports the exact generated bore center-to-center spacing within tolerance

@setups @carryover @simulation
Feature: Multi-Setup Stock Carryover
  As a CNC Machinist
  I want Setup 2 to inherit the remaining stock from Setup 1 after flipping the part
  So that flipped-side simulation reflects prior material removal instead of starting from uncut raw stock

  Scenario: Flipping a part 180 degrees with stock carryover starts Setup 2 from Setup 1's remaining stock
    Given a prismatic-block 3D model
    And a 3-axis setup with two-sided-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And a 3-axis setup with flipped-180-carryover-box stock
    And a facing operation with a flat-endmill cutter
    And stock simulation targets all setups
    When I run stock simulation
    Then Setup 2 begins from the stock already machined by Setup 1 rather than an uncut raw block
    And the simulated stock after Setup 2 preserves the cumulative material removed by both setups

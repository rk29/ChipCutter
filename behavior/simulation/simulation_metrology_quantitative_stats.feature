@simulation @metrology
Feature: Quantitative Simulation Metrology Statistics Across Surfaces
  As a CNC Machinist
  I want stock simulation to report consistent quantitative volume, gouge, surface deviation, finish, and holding-stub statistics across desktop, command-line, and automation interfaces
  So that I can verify cut accuracy against numeric shop tolerances before running a job on the machine

  @ignore
  Scenario: Single-setup stock simulation reports quantitative removed volume, remaining volume, and surface accuracy statistics
    Given a variable "allowance" with an arbitrary value between 0.8 and 2.4
    And a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock with $allowance mm top facing allowance
    And a facing operation with a flat-endmill cutter
    And baseline toolpaths have been generated for the setup
    When I run setup stock simulation
    Then I expect that simulation removed volume is > 0 mm3
    And I expect that simulation remaining volume is < simulation initial volume
    And I expect that simulation max gouge is <= 0.05 mm
    And I expect that simulation RMS deviation is <= 0.05 mm
    And I expect that simulation in-tolerance surface coverage is >= 95.0 %
    And I expect that simulation cycle time is > 0 s

  @ignore
  Scenario: Shallow ball-nose surfacing reports quantitative cutting speed, center-tip rubbing, and finish score statistics
    Given a circular-dome 3D model
    And a 3-axis setup with rectangular-box stock
    And a 3d-parallel operation with a ball-nose cutter
    And baseline toolpaths have been generated for the setup
    When I run setup stock simulation with surface finish metrology
    Then I expect that simulation median surface speed is > 0 m/min
    And I expect that simulation center-tip rubbing area is > 0 %
    And I expect that simulation finish score is between 0 and 100

  @ignore
  Scenario: Two-sided stock carryover reports cumulative material removal and surface accuracy across both setups
    Given a prismatic-block 3D model
    And a 3-axis setup with two-sided-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And a 3-axis setup with flipped-180-carryover-box stock
    And a facing operation with a flat-endmill cutter
    And baseline toolpaths have been generated for all setups
    When I run multi-setup stock simulation
    Then I expect that cumulative removed volume is > single-setup removed volume
    And I expect that cumulative max gouge is <= 0.05 mm
    And I expect that cumulative in-tolerance surface coverage is >= 90.0 %

  @ignore
  Scenario: Rotary stock simulation with holding stubs reports positive preserved holding-stub volume
    Given a rotary-cylinder-with-pocket 3D model
    And a 4-axis rotary setup with cylindrical stock
    And a rotary-indexed operation with a flat-endmill cutter preserving end holding stubs
    And baseline toolpaths have been generated for the setup
    When I run setup stock simulation
    Then I expect that simulation holding stub volume is > 0 mm3
    And I expect that simulation max gouge is <= 0.05 mm

  @ignore
  Scenario Outline: Querying simulation metrology with an invalid <fault> request is rejected with a specific error
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I submit an invalid <fault> simulation metrology query
    Then the simulation metrology query is rejected with a <fault> error

    Examples:
      | fault                    |
      | unsimulated-setup        |
      | out-of-range-setup-index |

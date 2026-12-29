@automation
Feature: Local Automation Fixture Update, Carryover Volumetric Build, Default Clearance, and Filtered Advisor
  As a CNC Machinist
  I want local automation to update existing fixtures in place, enforce canonical imported fixture clearance, run multi-setup volumetric carryover simulation with custom post provenance warnings during G-code builds, and filter machinability checks by setup or operation
  So that automated CAM pipelines match command-line and desktop safety guarantees

  Scenario: Local automation fixture update modifies an existing vise fixture clearance
    Given a variable "new_clearance" with an arbitrary value between 2.5 and 5.5
    And a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a vise fixture exists on the primary setup
    When I update the vise fixture clearance to $new_clearance mm through local automation
    Then local automation workholding listing shows fixture clearance $new_clearance mm

  Scenario: Local automation imported fixture model defaults to canonical 1 mm clearance
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I attach an imported fixture model with default clearance through local automation
    Then local automation workholding listing shows imported fixture clearance 1 mm

  Scenario: Local automation G-code build runs volumetric carryover simulation and reports custom post provenance
    Given a prismatic-block 3D model
    And a 3-axis setup with two-sided-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And a 3-axis setup with flipped-180-carryover-box stock
    And a facing operation with a flat-endmill cutter
    And a custom project-local post profile is assigned to the carryover setup
    When I build G-code for all setups through local automation
    Then the local automation build report confirms volumetric carryover simulation passed for both setups
    And the local automation build report includes a custom post provenance warning

  Scenario: Local automation machinability advisor filters findings to a single target operation
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And a 2d-contour operation with a flat-endmill cutter
    When I run local automation machinability advisor filtered to the second operation
    Then the filtered advisor report contains exactly 1 inspected operation

  Scenario: Local automation fixture update rejects an unknown fixture identifier
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I attempt to update a missing fixture through local automation
    Then local automation rejects the fixture update with a not-found error

@setups @stock
Feature: Setup Stock Modes and Validation
  As a CNC Machinist
  I want relative box, fixed box, and cylindrical stock modes to compute exact setup bounds and invalid stock or carryover configurations to fail validation
  So that machining operations always reference physically valid raw stock

  Scenario: Configuring relative box, fixed box, and cylindrical stock modes computes exact setup stock bounds
    Given a 3D part model with generated dimensions
    When I resolve the setup across relative box, fixed box, and cylindrical stock modes
    Then each stock mode computes exact setup stock bounds matching the generated parameters

  Scenario: Configuring fixed stock smaller than the part or with non-positive dimensions fails project validation
    Given a 3D part model with generated dimensions
    When I configure fixed stock smaller than the part
    And I validate the project
    Then project validation fails with an undersized stock error
    When I configure fixed stock with a non-positive dimension
    And I validate the project
    Then project validation fails with a non-positive stock dimension error

  Scenario: Configuring stock carryover to reference the same setup or a later setup fails project validation
    Given a multi-setup project with a 3D part model
    When I configure stock carryover to reference the same setup
    And I validate the project
    Then project validation fails with a self-referencing stock carryover error
    When I configure stock carryover to reference a later setup
    And I validate the project
    Then project validation fails with a forward stock carryover ordering error

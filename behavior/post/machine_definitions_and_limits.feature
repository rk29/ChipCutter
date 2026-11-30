@machines @validation
Feature: Machine Profile Protection and Travel Envelope Limits
  As a CNC Machinist
  I want built-in machine profiles to stay protected while cloning creates editable custom machines and project validation warns when stock exceeds travel limits
  So that I can customize machine definitions safely and catch oversized setups before machining

  Scenario: Cloning a built-in machine profile creates an editable custom machine while the built-in profile remains read-only
    Given a built-in read-only machine profile
    When I attempt to modify or delete the built-in machine profile and then clone it to a custom machine profile
    Then direct modification and deletion of the built-in machine profile are rejected while the cloned custom machine persists its updated travel limits and tool library

  Scenario: Project validation warns when setup stock exceeds the target machine's travel envelope
    Given a project whose setup raw stock exceeds the target machine's travel limits
    When I validate the project against its target machine profile
    Then project validation emits a travel-limit warning identifying the oversized stock and target machine
